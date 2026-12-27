import struct

import numpy as np

OPS = {0: 'ADD', 3: 'CONV_2D', 4: 'DEPTHWISE_CONV_2D', 6: 'DEQUANTIZE', 14: 'LOGISTIC', 17: 'MAX_POOL_2D',
       22: 'RESHAPE', 34: 'PAD', 54: 'PRELU'}
DTYPES = {0: np.float32, 1: np.float16, 2: np.int32, 3: np.uint8, 4: np.int64, 9: np.int8}


class Table:
    def __init__(self, buf, pos):
        self.b, self.pos = buf, pos
        vt = pos - struct.unpack_from('<i', buf, pos)[0]
        self.vt_len = struct.unpack_from('<H', buf, vt)[0]
        self.vt = vt

    def _off(self, i):
        o = 4 + 2 * i
        return struct.unpack_from('<H', self.b, self.vt + o)[0] if o < self.vt_len else 0

    def scalar(self, i, fmt, default=0):
        o = self._off(i)
        return struct.unpack_from('<' + fmt, self.b, self.pos + o)[0] if o else default

    def _target(self, i):
        o = self._off(i)
        if not o:
            return None
        p = self.pos + o
        return p + struct.unpack_from('<I', self.b, p)[0]

    def table(self, i):
        t = self._target(i)
        return None if t is None else Table(self.b, t)

    def vector(self, i, fmt):
        t = self._target(i)
        if t is None:
            return []
        n = struct.unpack_from('<I', self.b, t)[0]
        return list(struct.unpack_from('<%d%s' % (n, fmt), self.b, t + 4))

    def bytes(self, i):
        t = self._target(i)
        if t is None:
            return b''
        n = struct.unpack_from('<I', self.b, t)[0]
        return self.b[t + 4:t + 4 + n]

    def string(self, i):
        return self.bytes(i).decode()

    def tables(self, i):
        t = self._target(i)
        if t is None:
            return []
        n = struct.unpack_from('<I', self.b, t)[0]
        out = []
        for k in range(n):
            p = t + 4 + 4 * k
            out.append(Table(self.b, p + struct.unpack_from('<I', self.b, p)[0]))
        return out


def load(path):
    buf = open(path, 'rb').read()
    assert buf[4:8] == b'TFL3', '不是 TFLite 文件'
    model = Table(buf, struct.unpack_from('<I', buf, 0)[0])
    codes = []
    for oc in model.tables(1):
        code = max(oc.scalar(0, 'b'), oc.scalar(3, 'i'))
        codes.append(code)
    buffers = [b.bytes(0) for b in model.tables(4)]
    subgraphs = model.tables(2)
    assert len(subgraphs) == 1, '只支持一个子图'
    g = subgraphs[0]
    tensors = []
    for t in g.tables(0):
        dtype = DTYPES[t.scalar(1, 'b')]
        shape = t.vector(0, 'i')
        raw = buffers[t.scalar(2, 'I')]
        data = np.frombuffer(raw, dtype=dtype).reshape(shape) if raw else None
        tensors.append({'name': t.string(3), 'shape': shape, 'dtype': dtype, 'data': data})
    ops = []
    for o in g.tables(3):
        code = codes[o.scalar(0, 'I')]
        if code not in OPS:
            raise SystemExit('不认的算子编号 %d（只认 %s）' % (code, sorted(OPS.values())))
        ops.append({'op': OPS[code], 'inputs': o.vector(1, 'i'), 'outputs': o.vector(2, 'i'), 'opt': o.table(4)})
    return tensors, ops, g.vector(1, 'i'), g.vector(2, 'i')
