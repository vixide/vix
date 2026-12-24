# A language server for the cleanup before commit (T946): organize imports
# sorts the lines that start with "use ", formatting squeezes "fn  " to "fn ".
# Every notification and request is noted in the file named by argv[1].
import sys, json

log = open(sys.argv[1], 'a')
texts = {}


def read_msg():
    n = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.decode('ascii').strip()
        if line == '':
            return json.loads(sys.stdin.buffer.read(n))
        k, _, v = line.partition(':')
        if k.lower() == 'content-length':
            n = int(v)


def reply(mid, result):
    data = json.dumps({'jsonrpc': '2.0', 'id': mid, 'result': result}).encode('utf-8')
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(data))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()


def whole(text, new):
    end = {'line': text.count('\n'), 'character': 0}
    return [{'range': {'start': {'line': 0, 'character': 0}, 'end': end}, 'newText': new}]


while True:
    msg = read_msg()
    if msg is None or msg.get('method') == 'exit':
        break
    method, mid, p = msg.get('method') or '', msg.get('id'), msg.get('params') or {}
    doc = p.get('textDocument') or {}
    uri = doc.get('uri', '')
    log.write('%s %s\n' % (method, uri.rsplit('/', 1)[-1]))
    log.flush()
    text = texts.get(uri, '')
    if method == 'initialize':
        reply(mid, {'capabilities': {'textDocumentSync': 1, 'codeActionProvider': True,
                                     'documentFormattingProvider': True}})
    elif method == 'textDocument/didOpen':
        texts[uri] = doc['text']
    elif method == 'textDocument/didChange':
        texts[uri] = p['contentChanges'][-1]['text']
    elif method == 'textDocument/codeAction':
        lines = text.splitlines(True)
        uses = sorted(l for l in lines if l.startswith('use '))
        new = ''.join(uses + [l for l in lines if not l.startswith('use ')])
        reply(mid, [{'title': 'Organize Imports', 'kind': 'source.organizeImports',
                     'edit': {'changes': {uri: whole(text, new)}}}])
    elif method == 'textDocument/formatting':
        reply(mid, whole(text, text.replace('fn  ', 'fn ')))
    elif mid is not None:
        reply(mid, None)
