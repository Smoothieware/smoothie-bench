#!/usr/bin/env python3
"""Stage the firmware player to open files through the virtual SD adapter."""
import argparse
import hashlib
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    if output == source or source in output.parents:
        raise ValueError('output must be outside the input tree')
    raw = (source / 'Player.cpp').read_bytes()
    text = raw.decode()
    header_raw = (source / 'Player.h').read_bytes()
    header = header_raw.decode()
    for name in ('abort_thread', 'play_thread_exited', 'playing_file'):
        declaration = 'volatile bool ' + name + ';'
        if header.count(declaration) != 1:
            raise ValueError('unsupported firmware player synchronization layout')
        header = header.replace(declaration, 'std::atomic<bool> ' + name + ';')
    header = header.replace('#include <string>', '#include <atomic>\n#include <string>')
    header = header.replace('        std::string filename;',
                            '        std::string filename;\n        std::string pending_reset_filename;\n'
                            '        std::string pending_selection_filename;\n'
                            '        bool pending_selection_auto_start = false;\n'
                            '        bool pending_selection_direct = false;\n'
                            '        OutputStream *pending_selection_os = nullptr;\n'
                            '        OutputStream *pending_start_os = nullptr;')
    select_entry = '    HELP("M23 - select file")\n'
    if text.count(select_entry) != 1:
        raise ValueError('unsupported firmware player file selection layout')
    text = text.replace(select_entry, select_entry + '''
    if(params.empty()) {
        os.printf("file.open failed: empty filename\\n");
        return true;
    }
    if(!pending_selection_filename.empty() || !pending_reset_filename.empty()) {
        os.printf("File selection is already pending\\n");
        return true;
    }
    if(playing_file || suspended) {
        os.printf("Currently printing, abort print first\\n");
        return true;
    }
    if(current_file_handler != nullptr && !playing_file && !suspended) {
        pending_selection_filename = params;
        os.retain_work();
        pending_selection_os = &os;
        std::string abort_params;
        abort_command(abort_params, nullos);
        return true;
    }
''')
    select_start_entry = '    HELP("M32 - select file and start print");\n'
    if text.count(select_start_entry) != 1:
        raise ValueError('unsupported firmware player start-file layout')
    text = text.replace(select_start_entry, select_start_entry + '''
    if(params.empty()) {
        os.printf("file.open failed: empty filename\\n");
        return true;
    }
    if(!pending_selection_filename.empty() || !pending_reset_filename.empty()) {
        os.printf("File selection is already pending\\n");
        return true;
    }
    if(playing_file || suspended) {
        os.printf("Currently printing, abort print first\\n");
        return true;
    }
    if(current_file_handler != nullptr) {
        pending_selection_filename = params;
        pending_selection_auto_start = true;
        os.retain_work();
        pending_selection_os = &os;
        std::string abort_params;
        abort_command(abort_params, nullos);
        return true;
    }
''')
    start_entry = '            case 24: // start print\n'
    if text.count(start_entry) != 1:
        raise ValueError('unsupported firmware player start layout')
    text = text.replace(start_entry, start_entry + '''                if(!pending_selection_filename.empty()) {
                    if(pending_start_os) {
                        os.printf("File start is already pending\\n");
                    } else {
                        os.retain_work();
                        pending_start_os = &os;
                    }
                    break;
                }
''')
    reset_start = text.index('            case 26: // Reset print.')
    reset_end = text.index('            case 27:', reset_start)
    text = text[:reset_start] + '''            case 26: // Wait for the existing player to release its file.
                if(!pending_reset_filename.empty() || !pending_selection_filename.empty()) {
                    os.printf("Reset already pending\\n");
                } else if(this->current_file_handler != nullptr) {
                    pending_reset_filename = this->filename;
                    std::string cmd;
                    abort_command(cmd, nullos);
                } else {
                    os.printf("No file loaded\\n");
                }
                break;

''' + text[reset_end:]
    abort_idle = '    if(abort_flg && idle) {'
    completion = '    if(play_thread_exited) {'
    callback_end = '    }\n}\n\nvoid Player::player_thread()'
    if any(text.count(part) != 1 for part in (abort_idle, completion, callback_end)):
        raise ValueError('unsupported firmware player completion layout')
    text = text.replace(abort_idle, '    if(abort_flg && idle && ((pending_reset_filename.empty() && pending_selection_filename.empty()) || play_thread_exited.load())) {')
    text = text.replace(completion, '    if(play_thread_exited && ((pending_reset_filename.empty() && pending_selection_filename.empty()) || !abort_flg)) {')
    text = text.replace(callback_end, '''    }
    if(idle && !abort_flg && !pending_reset_filename.empty()) {
        std::string reset_filename = std::move(pending_reset_filename);
        pending_reset_filename.clear();
        play_command(reset_filename, nullos);
    }
    if(idle && !abort_flg && !pending_selection_filename.empty()) {
        std::string selected_filename = std::move(pending_selection_filename);
        pending_selection_filename.clear();
        bool auto_start = pending_selection_auto_start;
        pending_selection_auto_start = false;
        bool direct_play = pending_selection_direct;
        pending_selection_direct = false;
        OutputStream *selection_os = pending_selection_os;
        pending_selection_os = nullptr;
        if(direct_play) play_command(selected_filename, *selection_os);
        else if(auto_start) handle_m32(selected_filename, *selection_os);
        else handle_m23(selected_filename, *selection_os);
        selection_os->release_work();
        if(pending_start_os) {
            OutputStream *start_os = pending_start_os;
            pending_start_os = nullptr;
            if(current_file_handler) {
                playing_file = true;
                start_os->retain_reference();
                if(reply_os) reply_os->release_reference();
                reply_os = start_os;
            } else {
                start_os->printf("No file loaded\\n");
            }
            start_os->release_work();
        }
    }
}

void Player::player_thread()''')
    text = text.replace('if(Module::is_halted()) break;', 'if(abort_thread || Module::is_halted()) break;')
    queue_wait = '            while(!Conveyor::getInstance()->is_there_room()) {\n                vTaskDelay(delayms);\n            }'
    if text.count(queue_wait) != 1:
        raise ValueError('unsupported firmware player conveyor wait layout')
    text = text.replace(queue_wait, '''            while(!Conveyor::getInstance()->is_there_room() && !abort_thread && !Module::is_halted()) {
                vTaskDelay(delayms);
            }
            if(abort_thread || Module::is_halted()) {
                abort_thread = false;
                break;
            }''')
    exit_signal = '    play_thread_exited = true;'
    if text.count(exit_signal) != 1:
        raise ValueError('unsupported firmware player exit signal layout')
    text = text.replace(exit_signal, '    abort_thread = false;\n' + exit_signal)
    old = 'this->current_file_handler = fopen( this->filename.c_str(), "r");'
    include = '#include "Player.h"'
    if text.count(old) != 1 or text.count(include) != 1:
        raise ValueError('unsupported firmware player layout')
    play_entry = '    HELP("play file [-v] [-p] [-t]")\n'
    if text.count(play_entry) != 1:
        raise ValueError('unsupported firmware player boot ordering layout')
    text = text.replace(play_entry, play_entry +
                        '\n    // A user request wins over a deferred boot-file attempt.\n'
                        '''    this->booted = true;
    if(!pending_selection_filename.empty() || !pending_reset_filename.empty()) {
        os.printf("File selection is already pending\\n");
        return true;
    }
    if(!params.empty() && current_file_handler != nullptr && !playing_file && !suspended) {
        pending_selection_filename = params;
        pending_selection_direct = true;
        os.retain_work();
        pending_selection_os = &os;
        std::string abort_params;
        abort_command(abort_params, nullos);
        return true;
    }
''')
    stat_call = ('struct stat buf;\n    if (stat(filename.c_str(), &buf) >= 0) {\n'
                 '        file_size = buf.st_size;\n        os.printf("  File size %ld\\n", file_size);\n'
                 '    } else {\n        os.printf("WARNING - Could not get file size\\n");\n'
                 '        file_size = 0;\n    }')
    if text.count(stat_call) != 1:
        raise ValueError('unsupported firmware player metadata layout')
    text = text.replace(stat_call, 'os.printf("  File size %ld\\n", file_size);')
    playing = '    os.printf("Playing %s\\n", this->filename.c_str());'
    if text.count(playing) != 1:
        raise ValueError('unsupported firmware player startup layout')
    text = text.replace(playing, '''    off_t size = -1;
    if (fseeko(current_file_handler, 0, SEEK_END) == 0) {
        size = ftello(current_file_handler);
    }
    if (size < 0 || fseeko(current_file_handler, 0, SEEK_SET) != 0) {
        os.printf("ERROR: cannot seek print file\\n");
        fclose(current_file_handler);
        current_file_handler = nullptr;
        return true;
    }
    file_size = size;
''' + playing)
    task_failure = ('    if (status != pdPASS) {\n'
                    '        printf("Player: xTaskCreate failed, status=%ld\\n", status);\n'
                    '    }')
    if text.count(task_failure) != 1:
        raise ValueError('unsupported firmware player task creation layout')
    text = text.replace(task_failure, '''    if (status != pdPASS) {
        printf("Player: xTaskCreate failed, status=%ld\\n", status);
        playing_file = false;
        fclose(current_file_handler);
        current_file_handler = nullptr;
        filename.clear();
        file_size = 0;
        if (current_os) current_os->release_reference();
        current_os = nullptr;
        if (report_time) {
            if (reply_os) reply_os->release_reference();
            reply_os = nullptr;
            report_time = false;
        }
        os.printf("ERROR: cannot start player task\\n");
    }''')
    # Player output outlives the command queue reference and potentially the
    # network connection. Keep independent references for verbose output and
    # completion replies, including when both point at the same stream.
    reply = 'this->reply_os = &os;'
    if text.count(reply) != 2:
        raise ValueError('unsupported firmware player reply-stream layout')
    text = text.replace(reply, 'os.retain_reference();\n'
                        '                    if (this->reply_os) this->reply_os->release_reference();\n'
                        '                    this->reply_os = &os;')
    verbose = '        this->current_os = &os;'
    if text.count(verbose) != 1:
        raise ValueError('unsupported firmware player verbose-stream layout')
    text = text.replace(verbose, '        os.retain_reference();\n' + verbose)
    completed = '            this->reply_os = nullptr;'
    if text.count(completed) != 1:
        raise ValueError('unsupported firmware player completion layout')
    text = text.replace(completed, '            this->reply_os->release_reference();\n' + completed)
    worker_end = '    current_file_handler = nullptr;\n    this->current_os = nullptr;'
    if text.count(worker_end) != 1:
        raise ValueError('unsupported firmware player worker cleanup layout')
    text = text.replace(worker_end, '    current_file_handler = nullptr;\n'
                        '    if (this->current_os) this->current_os->release_reference();\n'
                        '    this->current_os = nullptr;')
    text = text.replace(include, include + '\n#include "v2_sd_stdio.h"')
    text = text.replace(old, 'this->current_file_handler = v2_sd_fopen( this->filename.c_str(), "r");')
    output.mkdir()
    (output / 'Player.cpp').write_text(text)
    (output / 'Player.h').write_text(header)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw), 'firmware_header': digest(header_raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
