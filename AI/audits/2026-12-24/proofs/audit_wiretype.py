#!/usr/bin/env python3
"""Audit proof for F-091 (unit level, no exploit): scripts/onnx_graph_digest.py gives the same
structural digest to two byte strings that differ only in the protobuf wire type of a known
field. Run: python3 -I -B audit_wiretype.py <worktree>/scripts
The optional second half needs the `onnx` package and shows what a real protobuf parser reads."""
import struct
import sys

sys.path.insert(0, sys.argv[1])
import onnx_graph_digest as d  # noqa: E402


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def key(num, wire):
    return varint(num << 3 | wire)


def ld(num, payload):
    return key(num, 2) + varint(len(payload)) + payload


def vi(num, v):
    return key(num, 0) + varint(v)


def value_info(name):
    return ld(1, name) + ld(2, ld(1, vi(1, 1)))


def model(graph):
    return vi(1, 7) + ld(8, vi(2, 13)) + ld(7, graph)


F01 = struct.pack("<f", 0.1)
F1 = struct.pack("<f", 1.0)
F5 = struct.pack("<f", 5.0)

# (a) float attribute: fixed32 (correct) versus a 4-byte length-delimited field (wrong wire type).
def leaky(attr_f):
    attr = ld(1, b"alpha") + attr_f + vi(20, 1)
    node = ld(1, b"x") + ld(2, b"y") + ld(4, b"LeakyRelu") + ld(5, attr)
    return model(ld(1, node) + ld(11, value_info(b"x")) + ld(12, value_info(b"y")))

a_ref = leaky(key(2, 5) + F01)
a_bad = leaky(ld(2, F01))

# (b) initializer: raw_data as bytes (correct) versus raw_data with wire type fixed32 that hides
# a float_data value.
def add(tensor_payload):
    tensor = vi(1, 1) + vi(2, 1) + ld(8, b"w") + tensor_payload
    node = ld(1, b"x") + ld(1, b"w") + ld(2, b"y") + ld(4, b"Add")
    return model(ld(1, node) + ld(5, tensor) + ld(11, value_info(b"x")) + ld(12, value_info(b"y")))

b_ref = add(ld(9, F1))
b_bad = add(key(9, 5) + F1 + ld(4, F5))

for label, ref, bad in (("float attribute", a_ref, a_bad), ("raw_data", b_ref, b_bad)):
    print(label, "bytes differ:", ref != bad,
          "| digest equal:", d.digest_bytes(ref) == d.digest_bytes(bad))

try:
    import onnx
    from onnx import numpy_helper
except Exception as error:  # the real-parser half is optional
    print("onnx package not available:", type(error).__name__)
else:
    for label, blob in (("ref", a_ref), ("bad", a_bad)):
        print("attribute alpha as parsed by onnx,", label, "=",
              onnx.load_from_string(blob).graph.node[0].attribute[0].f)
    for label, blob in (("ref", b_ref), ("bad", b_bad)):
        print("initializer w as parsed by onnx,", label, "=",
              numpy_helper.to_array(onnx.load_from_string(blob).graph.initializer[0]).tolist())
