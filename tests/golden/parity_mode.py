"""Select the isolated board mode before a golden scenario orders a machine."""
import json
import os
import urllib.request


def configure(w):
    mode = os.environ['PARITY_MODE']
    assert mode in ('exact', 'fast')
    # Configure the isolated server before any board exists. Stay on the workshop page
    # so navigation cannot cancel in-flight template and board requests.
    body = json.dumps({'boards': {'emulation': mode}}).encode()
    request = urllib.request.Request(w.api_url + '/settings', data=body, method='PATCH',
                                     headers={'Content-Type': 'application/json'})
    with urllib.request.urlopen(request) as response:
        w.check(response.status == 200, 'mode saved')
    w.check(w.get('/settings')['boards']['emulation'] == mode, 'mode read back')
    return mode
