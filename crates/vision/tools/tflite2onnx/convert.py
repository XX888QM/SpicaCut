import os
import sys

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tfl  # noqa: E402

ACT = {0: None, 1: 'Relu', 3: 'Relu6'}


def same_pads(size, k, s, d, padding):
    if padding == 1:
        return 0, 0
    eff = (k - 1) * d + 1
    out = -(-size // s)
    total = max((out - 1) * s + eff - size, 0)
    return total // 2, total - total // 2


def convert(src, dst):
    tensors, ops, g_in, g_out = tfl.load(src)
    nodes, inits = [], []
    const = {}
    name = {}
    for i, t in enumerate(tensors):
        if t['data'] is not None:
            const[i] = t['data']

    def init(n, arr):
        inits.append(numpy_helper.from_array(np.ascontiguousarray(arr), n))
        return n

    def act(code, x, out):
        a = ACT.get(code, 'bad')
        if a == 'bad':
            raise SystemExit('不认的激活 %d' % code)
        if a is None:
            return x
        if a == 'Relu':
            nodes.append(helper.make_node('Relu', [x], [out]))
        else:
            nodes.append(helper.make_node('Clip', [x, init(out + '_lo', np.float32(0)), init(out + '_hi', np.float32(6))], [out]))
        return out

    (inp,) = g_in
    nodes.append(helper.make_node('Transpose', [tensors[inp]['name']], ['x_nchw'], perm=[0, 3, 1, 2]))
    name[inp] = 'x_nchw'
    for k, o in enumerate(ops):
        ins, (out,) = o['inputs'], o['outputs']
        y = 't%d' % out
        op, opt = o['op'], o['opt']
        if op == 'DEQUANTIZE':
            const[out] = const[ins[0]].astype(np.float32)
            continue
        x = name[ins[0]]
        if op in ('CONV_2D', 'DEPTHWISE_CONV_2D'):
            w, b = const[ins[1]], const[ins[2]] if len(ins) > 2 and ins[2] >= 0 else None
            _, h_in, w_in, c_in = tensors[ins[0]]['shape']
            if op == 'CONV_2D':
                pad, sw, sh, fa = opt.scalar(0, 'b'), opt.scalar(1, 'i'), opt.scalar(2, 'i'), opt.scalar(3, 'b')
                dw, dh = opt.scalar(4, 'i', 1), opt.scalar(5, 'i', 1)
                W, group = w.transpose(0, 3, 1, 2), 1
            else:
                pad, sw, sh, fa = opt.scalar(0, 'b'), opt.scalar(1, 'i'), opt.scalar(2, 'i'), opt.scalar(4, 'b')
                dw, dh = opt.scalar(5, 'i', 1), opt.scalar(6, 'i', 1)
                W, group = w.transpose(3, 0, 1, 2), c_in
            kh, kw = W.shape[2], W.shape[3]
            (t0, t1), (l0, l1) = same_pads(h_in, kh, sh, dh, pad), same_pads(w_in, kw, sw, dw, pad)
            args = [x, init('w%d' % k, W)] + ([init('b%d' % k, b)] if b is not None else [])
            pre = y + '_pre' if ACT.get(fa) else y
            nodes.append(helper.make_node('Conv', args, [pre], strides=[sh, sw], pads=[t0, l0, t1, l1], dilations=[dh, dw], group=group, kernel_shape=[kh, kw]))
            act(fa, pre, y)
        elif op == 'MAX_POOL_2D':
            pad, sw, sh, fw, fh, fa = (opt.scalar(i, f) for i, f in enumerate('biiiib'))
            _, h_in, w_in, _ = tensors[ins[0]]['shape']
            (t0, t1), (l0, l1) = same_pads(h_in, fh, sh, 1, pad), same_pads(w_in, fw, sw, 1, pad)
            assert fa == 0
            nodes.append(helper.make_node('MaxPool', [x], [y], kernel_shape=[fh, fw], strides=[sh, sw], pads=[t0, l0, t1, l1]))
        elif op == 'PAD':
            p = const[ins[1]].astype(np.int64)
            p = p[[0, 3, 1, 2]]
            nodes.append(helper.make_node('Pad', [x, init('p%d' % k, np.concatenate([p[:, 0], p[:, 1]]))], [y], mode='constant'))
        elif op == 'PRELU':
            a = const[ins[1]]
            assert a.shape[-1] == tensors[ins[0]]['shape'][-1] and a.size == a.shape[-1], a.shape
            nodes.append(helper.make_node('PRelu', [x, init('a%d' % k, a.reshape(-1, 1, 1))], [y]))
        elif op == 'ADD':
            assert ins[1] not in const and tensors[ins[0]]['shape'] == tensors[ins[1]]['shape']
            fa = opt.scalar(0, 'b') if opt else 0
            pre = y + '_pre' if ACT.get(fa) else y
            nodes.append(helper.make_node('Add', [x, name[ins[1]]], [pre]))
            act(fa, pre, y)
        elif op == 'LOGISTIC':
            nodes.append(helper.make_node('Sigmoid', [x], [y]))
        elif op == 'RESHAPE':
            nodes.append(helper.make_node('Transpose', [x], [y + '_nhwc'], perm=[0, 2, 3, 1]))
            shape = np.array(tensors[out]['shape'], np.int64)
            nodes.append(helper.make_node('Reshape', [y + '_nhwc', init('s%d' % k, shape)], [y]))
            name[out] = y
            continue
        else:
            raise SystemExit('没写 ' + op)
        name[out] = y
    outputs = []
    for o in g_out:
        t = tensors[o]
        if len(t['shape']) == 4:
            nodes.append(helper.make_node('Transpose', [name[o]], [t['name']], perm=[0, 2, 3, 1]))
        else:
            nodes.append(helper.make_node('Identity', [name[o]], [t['name']]))
        outputs.append(helper.make_tensor_value_info(t['name'], TensorProto.FLOAT, t['shape']))
    graph = helper.make_graph(nodes, 'face_mesh_478', [helper.make_tensor_value_info(tensors[inp]['name'], TensorProto.FLOAT, tensors[inp]['shape'])], outputs, inits)
    m = helper.make_model(graph, opset_imports=[helper.make_opsetid('', 13)], producer_name='yunxin tflite2onnx')
    m.ir_version = 7
    m.doc_string = 'MediaPipe Face Mesh V2 (face_landmarks_detector.tflite from face_landmarker.task), Apache-2.0, Google LLC. Converted offline.'
    onnx.checker.check_model(m)
    onnx.save(m, dst)
    print('%s：%d 个节点，%d 个常量，%d 字节' % (dst, len(nodes), len(inits), os.path.getsize(dst)))


if __name__ == '__main__':
    if len(sys.argv) != 3:
        raise SystemExit("Usage: convert.py input.tflite output.onnx")
    convert(sys.argv[1], sys.argv[2])
