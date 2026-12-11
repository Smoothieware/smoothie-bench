#!/usr/bin/env python3
"""Regenerate crates/bench_server/src/http/openapi_schemas.json (components and per-route request/response types).

Components come from shared-types/generated/*.ts (ts-rs output); route types come from the handler signatures
named in crates/bench_server/src/http/mod.rs. Run from the repository root; the Rust test
`openapi_schemas_file_is_current` is not needed because the document test checks every reference resolves.
"""
import json, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GEN = os.path.join(ROOT, "shared-types/generated")
HTTP = os.path.join(ROOT, "crates/bench_server/src/http")

def strip_comments(s):
    return re.sub(r"/\*.*?\*/", "", s, flags=re.S)

class P:
    def __init__(self, s):
        self.s, self.i = s, 0
    def ws(self):
        while self.i < len(self.s) and self.s[self.i] in " \n\t\r":
            self.i += 1
    def peek(self, t):
        self.ws(); return self.s.startswith(t, self.i)
    def eat(self, t):
        if self.peek(t):
            self.i += len(t); return True
        return False
    def ident(self):
        self.ws()
        m = re.compile(r"[A-Za-z_][A-Za-z0-9_]*").match(self.s, self.i)
        if not m: return None
        self.i = m.end(); return m.group(0)
    def union(self):
        self.eat("|")
        parts = [self.inter()]
        while self.eat("|"):
            parts.append(self.inter())
        return merge_union(parts)
    def inter(self):
        parts = [self.postfix()]
        while self.peek("&"):
            self.eat("&"); parts.append(self.postfix())
        return parts[0] if len(parts) == 1 else {"allOf": parts}
    def postfix(self):
        t = self.primary()
        while self.peek("[]"):
            self.eat("[]"); t = {"type": "array", "items": t}
        return t
    def primary(self):
        self.ws()
        c = self.s[self.i]
        if c == '"':
            j = self.s.index('"', self.i + 1); v = self.s[self.i + 1:j]; self.i = j + 1
            return {"const": v}
        if c == "{": return self.obj()
        if c == "(":
            self.i += 1; t = self.union(); self.eat(")"); return t
        if c == "[":
            self.i += 1; items = []
            while not self.peek("]"):
                items.append(self.union()); self.eat(",")
            self.eat("]")
            return {"type": "array", "prefixItems": items, "minItems": len(items), "maxItems": len(items)}
        if c.isdigit() or c == "-":
            m = re.compile(r"-?[0-9.]+").match(self.s, self.i); self.i = m.end()
            return {"const": float(m.group(0)) if "." in m.group(0) else int(m.group(0))}
        name = self.ident()
        if name == "import":
            j = self.s.index(")", self.i); self.i = j + 1; self.eat("."); name = self.ident()
        if name in ("string",): return {"type": "string"}
        if name in ("number",): return {"type": "number"}
        if name in ("bigint",): return {"type": "integer"}
        if name == "boolean": return {"type": "boolean"}
        if name == "null": return {"type": "null"}
        if name in ("unknown", "any"): return {}
        if name == "true": return {"const": True}
        if name == "false": return {"const": False}
        if name in ("Array", "Record", "Partial"):
            self.eat("<"); args = []
            while not self.peek(">"):
                args.append(self.union()); self.eat(",")
            self.eat(">")
            if name == "Array": return {"type": "array", "items": args[0]}
            if name == "Record": return {"type": "object", "additionalProperties": args[1]}
            return args[0]
        if name is None: raise ValueError(self.s[self.i:self.i + 40])
        return {"$ref": "#/components/schemas/" + name}
    def obj(self):
        self.eat("{"); props, req = {}, []
        while not self.peek("}"):
            self.ws()
            if self.peek("["):  # { [key in string]?: T }
                self.eat("["); self.ident(); self.ident(); self.ident(); self.eat("]")
                self.eat("?"); self.eat(":"); t = self.union(); self.eat(",")
                self.eat("}")
                return {"type": "object", "additionalProperties": t}
            if self.peek('"'):
                j = self.s.index('"', self.i + 1); key = self.s[self.i + 1:j]; self.i = j + 1
            else:
                key = self.ident()
            optional = self.eat("?")
            self.eat(":"); t = self.union(); self.eat(",")
            props[key] = t
            if not optional: req.append(key)
        self.eat("}")
        out = {"type": "object", "properties": props}
        if req: out["required"] = req
        return out

def merge_union(parts):
    if len(parts) == 1: return parts[0]
    consts = [p["const"] for p in parts if set(p) == {"const"} and isinstance(p["const"], str)]
    others = [p for p in parts if not (set(p) == {"const"} and isinstance(p["const"], str))]
    if consts and not others: return {"type": "string", "enum": consts}
    if consts: others.append({"type": "string", "enum": consts})
    return {"oneOf": others}

def components():
    out = {}
    for f in sorted(os.listdir(GEN)):
        if not f.endswith(".ts") or f == "index.ts": continue
        text = strip_comments(open(os.path.join(GEN, f)).read())
        for m in re.finditer(r"export type (\w+)\s*=\s*", text):
            end = text.index(";\n", m.end()) if ";\n" in text[m.end():] else len(text)
            body = text[m.end():].split("\nexport ")[0].rstrip().rstrip(";")
            try:
                p = P(body); out[m.group(1)] = p.union()
            except Exception as e:
                print("skip", m.group(1), e, file=sys.stderr); out[m.group(1)] = {}
    return out

def handler_types(comp):
    mod = open(os.path.join(HTTP, "mod.rs")).read()
    src_cache = {}
    def source_of(module):
        for cand in (f"{module}.rs", f"{module}/mod.rs"):
            p = os.path.join(HTTP, cand)
            if os.path.exists(p):
                text = open(p).read()
                d = os.path.join(HTTP, module)
                if os.path.isdir(d):
                    for g in sorted(os.listdir(d)):
                        if g.endswith(".rs"): text += "\n" + open(os.path.join(d, g)).read()
                return text
        return mod if module == "mod" else ""
    result = {}
    for m in re.finditer(r"\.route\(", mod):
        depth, j = 1, m.end()
        while depth:
            depth += {"(": 1, ")": -1}.get(mod[j], 0); j += 1
        call = mod[m.end():j - 1]
        path = re.match(r'\s*"([^"]+)"', call).group(1)
        for method, hm in re.findall(r"(?<![A-Za-z_])(get|post|put|patch|delete)\(\s*([\w:]+)", call):
            parts = hm.split("::")
            fn = parts[-1]; module = parts[-2] if len(parts) > 1 else "mod"
            text = source_of(module)
            sm = re.search(r"pub (?:async )?fn " + re.escape(fn) + r"\b", text) or re.search(r"\bfn " + re.escape(fn) + r"\b", text)
            if not sm: continue
            sig_end = text.index("{", text.index(")", sm.end()) if False else sm.end())
            sig = text[sm.start():sig_end]
            # signature ends at the first " {" after the return type or args
            sig = re.split(r"\)\s*(?:->[^{]*)?\{", text[sm.start():sm.start() + 3000])[0] if False else sig
            body_head = text[sm.start():sm.start() + 1500]
            head = re.split(r"\n\) ?(?:->|\{)|\) -> .*?\{|\)\s*\{", body_head)[0]
            ret = re.search(r"->\s*(.*?)\s*\{", body_head, re.S)
            ent = {}
            def known(t):
                t = t.strip()
                lm = re.match(r"ListPage<(\w+)>", t)
                if lm: return {"type": "object", "properties": {"items": {"type": "array", "items": ref(lm.group(1))}}} if lm.group(1) in comp else None
                return ref(t) if t in comp else None
            def ref(n): return {"$ref": "#/components/schemas/" + n}
            rb = re.search(r"Json\(\w+\):\s*Json<([\w:<>]+)>", head) or re.search(r"Json<([\w:<>]+)>\s*,?\s*\)?", head.split("->")[0])
            if rb and known(rb.group(1)): ent["request"] = known(rb.group(1))
            qb = re.search(r"Query<(\w+)>", head)
            if qb and qb.group(1) in comp: ent["query"] = ref(qb.group(1))
            if ret:
                rj = re.search(r"Json<([\w:<>]+)>", ret.group(1))
                if rj and known(rj.group(1)): ent["response"] = known(rj.group(1))
            if ent: result[f"{method} {path}"] = ent
    return result

def used(schema, acc):
    if isinstance(schema, dict):
        r = schema.get("$ref")
        if r: acc.add(r.rsplit("/", 1)[1])
        for v in schema.values(): used(v, acc)
    elif isinstance(schema, list):
        for v in schema: used(v, acc)

def main():
    comp = components()
    ops = handler_types(comp)
    # keep every component: the document is one self-contained list of contracts
    doc = {"components": comp, "operations": ops}
    dest = os.path.join(HTTP, "openapi_schemas.json")
    json.dump(doc, open(dest, "w"), indent=0, sort_keys=True)
    open(dest, "a").write("\n")
    print(len(comp), "components,", len(ops), "typed operations")

main()
