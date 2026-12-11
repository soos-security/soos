#!/usr/bin/env python3
# =============================================================================
# scripts/onnx_graph_digest.py — Structural digest of an ONNX graph (stdlib only)
# =============================================================================
# Computes a canonical, name-independent description of an ONNX model and its
# SHA-256 ("structural digest"), so that two exports of the same network can be
# proven to be the same graph, not only the same weights (GitHub #554, review
# finding INFR-02; ADR 2026-12-11 "Structural Provenance Check of Third-Party
# ONNX Models").
#
# The digest covers everything that defines what the graph computes:
#   - the operator set imports (domain, version);
#   - the graph inputs and outputs (element type, rank, static dimensions);
#   - every node, in file order: domain, op type, every attribute (name, type
#     and exact value, tensor attributes of Constant nodes included) and its
#     input and output edges;
#   - every initializer: element type, dimensions and the SHA-256 of its exact
#     little-endian bytes, whatever protobuf field stored them;
#   - every initializer also listed as a graph input (a default the caller may
#     override), with its position among the inputs.
# Tensor and node names are replaced by canonical names (graph input i, node n
# output k, initializer first consumed by node n slot k), so two exports that
# only name things differently have the same digest. A node, an operator, an
# edge, a constant or one bit of a weight that differs changes it.
#
# Ignored on purpose (they do not change what is computed): producer name and
# version, ir_version, model version, doc strings, node names, metadata_props,
# value_info shape hints and dim_param names (a symbolic dimension is "?").
# Anything this tool cannot canonicalise fails closed with exit 2: external
# data, sparse initializers, subgraph or type-proto attributes, functions,
# training info, malformed protobuf, and a single-valued field that appears
# more than once (ONNX Runtime would merge the repeated messages).
#
# The parser is a minimal protobuf wire-format reader written against the
# public onnx.proto field numbers; it needs no onnx package, so the
# repository invariants can run it on any host with python3.
#
# Usage:
#   python3 -I scripts/onnx_graph_digest.py MODEL.onnx [MODEL.onnx ...]
#       prints "<digest>  <path>" per file
#   python3 -I scripts/onnx_graph_digest.py --compare REFERENCE CANDIDATE
#       exit 0 when the graphs are structurally identical, 1 with the first
#       difference otherwise
#   python3 -I scripts/onnx_graph_digest.py --self-test
# =============================================================================

import hashlib
import json
import struct
import sys

MAX_MODEL_BYTES = 512 * 1024 * 1024

# onnx.proto TensorProto.DataType -> (name, struct format of one element or None)
DATA_TYPES = {
    1: ("FLOAT", "f"), 2: ("UINT8", "B"), 3: ("INT8", "b"), 4: ("UINT16", "H"),
    5: ("INT16", "h"), 6: ("INT32", "i"), 7: ("INT64", "q"), 8: ("STRING", None),
    9: ("BOOL", "B"), 10: ("FLOAT16", "H"), 11: ("DOUBLE", "d"), 12: ("UINT32", "I"),
    13: ("UINT64", "Q"), 16: ("BFLOAT16", "H"),
}
# Types whose typed values live in TensorProto.int32_data (field 5).
INT32_DATA_TYPES = {2, 3, 4, 5, 6, 9, 10, 16}

# AttributeProto.AttributeType
ATTR_FLOAT, ATTR_INT, ATTR_STRING, ATTR_TENSOR, ATTR_GRAPH = 1, 2, 3, 4, 5
ATTR_FLOATS, ATTR_INTS, ATTR_STRINGS, ATTR_TENSORS, ATTR_GRAPHS = 6, 7, 8, 9, 10
ATTR_SPARSE_TENSOR, ATTR_SPARSE_TENSORS, ATTR_TYPE_PROTO, ATTR_TYPE_PROTOS = 11, 12, 13, 14

WIRE_VARINT, WIRE_FIXED64, WIRE_LEN, WIRE_FIXED32 = 0, 1, 2, 5


class Unsupported(Exception):
    """The model uses a feature this tool cannot canonicalise (fail closed)."""


# ----------------------------------------------------------------------------
# Protobuf wire format
# ----------------------------------------------------------------------------

def read_varint(data, pos):
    result, shift = 0, 0
    while True:
        if pos >= len(data):
            raise Unsupported("truncated varint")
        byte = data[pos]
        pos += 1
        result |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return result, pos
        shift += 7
        if shift >= 70:
            raise Unsupported("varint too long")


def fields(data):
    """Decode one message into {field_number: [(wire_type, value), ...]}."""
    out = {}
    pos = 0
    while pos < len(data):
        key, pos = read_varint(data, pos)
        number, wire = key >> 3, key & 7
        if number == 0:
            raise Unsupported("field number 0")
        if wire == WIRE_VARINT:
            value, pos = read_varint(data, pos)
        elif wire == WIRE_FIXED64:
            value, pos = data[pos:pos + 8], pos + 8
        elif wire == WIRE_LEN:
            length, pos = read_varint(data, pos)
            value, pos = data[pos:pos + length], pos + length
        elif wire == WIRE_FIXED32:
            value, pos = data[pos:pos + 4], pos + 4
        else:
            raise Unsupported(f"wire type {wire}")
        if pos > len(data):
            raise Unsupported("truncated field")
        out.setdefault(number, []).append((wire, value))
    return out


def signed64(value):
    return value - (1 << 64) if value >= 1 << 63 else value


def one(msg, number, what, default=None):
    """Single-valued field. Protobuf parsers keep the last scalar but merge every occurrence
    of an embedded message, so a repeated single-valued field fails closed: the digest must
    never describe less than ONNX Runtime loads."""
    values = msg.get(number, [])
    if len(values) > 1:
        raise Unsupported(f"single-valued field {what} (number {number}) appears {len(values)} times")
    return values[0][1] if values else default


def strings(msg, number):
    return [bytes(v).decode("utf-8", "strict") for _, v in msg.get(number, [])]


def string(msg, number, what, default=""):
    value = one(msg, number, what)
    return default if value is None else bytes(value).decode("utf-8", "strict")


def varints(msg, number):
    """Repeated varint field, packed or not, as unsigned 64-bit values."""
    out = []
    for wire, value in msg.get(number, []):
        if wire == WIRE_VARINT:
            out.append(value)
        elif wire == WIRE_LEN:
            pos = 0
            while pos < len(value):
                item, pos = read_varint(value, pos)
                out.append(item)
        else:
            raise Unsupported(f"field {number}: wire type {wire} for a varint")
    return out


def fixed(msg, number, width):
    """Repeated fixed32/fixed64 field, packed or not, as raw little-endian bytes."""
    chunks = []
    for wire, value in msg.get(number, []):
        if wire in (WIRE_FIXED32, WIRE_FIXED64) or (wire == WIRE_LEN and len(value) % width == 0):
            chunks.append(bytes(value))
        else:
            raise Unsupported(f"field {number}: wire type {wire} for a fixed{width * 8}")
    return b"".join(chunks)


# ----------------------------------------------------------------------------
# Canonical form
# ----------------------------------------------------------------------------

def tensor_bytes(tensor):
    """Element type, dims and the exact little-endian bytes of a TensorProto."""
    if tensor.get(13) or signed64(one(tensor, 14, "tensor data_location", 0)) != 0:
        raise Unsupported("external tensor data")
    if tensor.get(3):
        raise Unsupported("segmented tensor")
    data_type = one(tensor, 2, "tensor data_type", 0)
    if data_type not in DATA_TYPES:
        raise Unsupported(f"tensor element type {data_type}")
    dims = [signed64(d) for d in varints(tensor, 1)]
    name, fmt = DATA_TYPES[data_type]
    raw = one(tensor, 9, "tensor raw_data")
    if raw is not None:
        payload = bytes(raw)
    elif data_type == 8:
        payload = b"".join(struct.pack("<Q", len(s)) + s for s in (bytes(v) for _, v in tensor.get(6, [])))
    elif data_type == 1:
        payload = fixed(tensor, 4, 4)
    elif data_type == 11:
        payload = fixed(tensor, 10, 8)
    elif data_type == 7:
        payload = b"".join(struct.pack("<q", signed64(v)) for v in varints(tensor, 7))
    elif data_type in (12, 13):
        payload = b"".join(struct.pack("<" + fmt, v) for v in varints(tensor, 11))
    elif data_type in INT32_DATA_TYPES:
        # int32_data holds sign-extended values or float16 bit patterns: keep the low bits.
        mask = (1 << (8 * struct.calcsize(fmt))) - 1
        payload = b"".join(struct.pack("<" + fmt.upper(), v & mask) for v in varints(tensor, 5))
    else:
        raise Unsupported(f"tensor element type {name}")
    return name, dims, payload


def canonical_tensor(tensor):
    name, dims, payload = tensor_bytes(tensor)
    return {"type": name, "dims": dims, "sha256": hashlib.sha256(payload).hexdigest()}


def canonical_value_info(info):
    type_proto = fields(bytes(one(info, 2, "value_info type", b"")))
    if 1 not in type_proto:
        raise Unsupported("non-tensor graph input or output")
    tensor_type = fields(bytes(one(type_proto, 1, "type tensor_type")))
    elem = one(tensor_type, 1, "tensor_type elem_type", 0)
    shape = None
    if 2 in tensor_type:
        shape = []
        for _, dim in fields(bytes(one(tensor_type, 2, "tensor_type shape"))).get(1, []):
            dim = fields(bytes(dim))
            if dim.get(1) and dim.get(2):
                raise Unsupported("dimension with both dim_value and dim_param")
            value = one(dim, 1, "dimension dim_value")
            one(dim, 2, "dimension dim_param")
            shape.append(signed64(value) if value is not None else "?")
    return {"elem_type": DATA_TYPES.get(elem, (str(elem), None))[0], "shape": shape}


def canonical_attribute(attr):
    name = string(attr, 1, "attribute name")
    if attr.get(21):
        raise Unsupported(f"attribute {name}: reference attribute")
    kind = one(attr, 20, f"attribute {name} type", 0)
    if kind == ATTR_FLOAT:
        value = bytes(one(attr, 2, f"attribute {name} float", b"\0\0\0\0")).hex()
    elif kind == ATTR_INT:
        value = signed64(one(attr, 3, f"attribute {name} int", 0))
    elif kind == ATTR_STRING:
        value = bytes(one(attr, 4, f"attribute {name} string", b"")).hex()
    elif kind == ATTR_TENSOR:
        value = canonical_tensor(fields(bytes(one(attr, 5, f"attribute {name} tensor attribute", b""))))
    elif kind == ATTR_FLOATS:
        value = fixed(attr, 7, 4).hex()
    elif kind == ATTR_INTS:
        value = [signed64(v) for v in varints(attr, 8)]
    elif kind == ATTR_STRINGS:
        value = [bytes(v).hex() for _, v in attr.get(9, [])]
    elif kind == ATTR_TENSORS:
        value = [canonical_tensor(fields(bytes(v))) for _, v in attr.get(10, [])]
    else:
        raise Unsupported(f"attribute {name}: type {kind}")
    return {"name": name, "type": kind, "value": value}


def canonical_model(data):
    if len(data) > MAX_MODEL_BYTES:
        raise Unsupported("model larger than the size bound")
    model = fields(data)
    for number, what in ((20, "training info"), (25, "functions")):
        if model.get(number):
            raise Unsupported(what)
    opsets = []
    for _, opset in model.get(8, []):
        opset = fields(bytes(opset))
        opsets.append([string(opset, 1, "opset_import domain"), signed64(one(opset, 2, "opset_import version", 0))])
    graph_bytes = one(model, 7, "model graph")
    if graph_bytes is None:
        raise Unsupported("no graph")
    graph = fields(bytes(graph_bytes))
    if graph.get(15):
        raise Unsupported("sparse initializers")

    initializers = {}
    for _, tensor in graph.get(5, []):
        tensor = fields(bytes(tensor))
        tname = string(tensor, 8, "initializer name")
        if tname in initializers:
            raise Unsupported(f"duplicate initializer {tname}")
        initializers[tname] = canonical_tensor(tensor)

    names = {"": ""}
    inputs = []
    overridable = {}
    for position, (_, info) in enumerate(graph.get(11, [])):
        info = fields(bytes(info))
        iname = string(info, 1, "graph input name")
        if iname in names or iname in overridable:
            raise Unsupported(f"duplicate graph input {iname}")
        if iname in initializers:
            # An initializer listed as a graph input is a default the caller may override
            # (IR < 4 lists every initializer this way): recorded below, never dropped.
            overridable[iname] = (position, canonical_value_info(info))
            continue
        names[iname] = f"input:{len(inputs)}"
        inputs.append(canonical_value_info(info))

    used_initializers = {}
    nodes = []
    for index, (_, node) in enumerate(graph.get(1, [])):
        node = fields(bytes(node))
        node_inputs = []
        for slot, iname in enumerate(strings(node, 1)):
            if iname not in names and iname in initializers:
                canonical = f"init:{index}:{slot}"
                names[iname] = canonical
                used_initializers[canonical] = initializers[iname]
            if iname not in names:
                raise Unsupported(f"node {index} reads undefined tensor (graph not topologically sorted?)")
            node_inputs.append(names[iname])
        node_outputs = []
        for slot, oname in enumerate(strings(node, 2)):
            if oname:
                if oname in names or oname in initializers:
                    raise Unsupported(f"tensor produced twice by node {index}")
                names[oname] = f"node:{index}:{slot}"
            node_outputs.append(names[oname] if oname else "")
        attributes = sorted(
            (canonical_attribute(fields(bytes(a))) for _, a in node.get(5, [])),
            key=lambda a: a["name"],
        )
        nodes.append({
            "domain": string(node, 7, f"node {index} domain"),
            "op_type": string(node, 4, f"node {index} op_type"),
            "overload": string(node, 8, f"node {index} overload"),
            "inputs": node_inputs,
            "outputs": node_outputs,
            "attributes": attributes,
        })

    outputs = []
    for _, info in graph.get(12, []):
        info = fields(bytes(info))
        oname = string(info, 1, "graph output name")
        if oname not in names:
            raise Unsupported(f"graph output {oname} is never produced")
        described = canonical_value_info(info)
        described["tensor"] = names[oname]
        outputs.append(described)

    unused = sorted(n for n in initializers if n not in names)
    canonical = {
        "format": "soos-onnx-structure-v1",
        "opset_import": sorted(opsets),
        "inputs": inputs,
        "outputs": outputs,
        "nodes": nodes,
        "initializers": used_initializers,
        "unused_initializers": sorted(initializers[n]["sha256"] for n in unused),
    }
    if overridable:
        # Only present when the graph has one, so the digests of every other model are unchanged.
        canonical["overridable_initializers"] = [
            dict(info, position=position,
                 tensor=names.get(iname, "unused:" + initializers[iname]["sha256"]))
            for iname, (position, info) in sorted(overridable.items(), key=lambda item: item[1][0])
        ]
    return canonical


def canonical_json(model):
    return json.dumps(model, sort_keys=True, separators=(",", ":")).encode("ascii")


def digest_bytes(data):
    return hashlib.sha256(canonical_json(canonical_model(data))).hexdigest()


def first_difference(reference, candidate):
    """Human-readable location of the first structural difference, or None."""
    for key in ("opset_import", "inputs", "outputs"):
        if reference[key] != candidate[key]:
            return f"{key} differ: {reference[key]} vs {candidate[key]}"
    ref_nodes, cand_nodes = reference["nodes"], candidate["nodes"]
    for index, (a, b) in enumerate(zip(ref_nodes, cand_nodes)):
        if a != b:
            keys = ", ".join(k for k in sorted(a) if a[k] != b.get(k))
            return (f"node {index} differs in {keys}: {a['op_type']} {a['inputs']} -> {a['outputs']} "
                    f"vs {b['op_type']} {b['inputs']} -> {b['outputs']}")
    if len(ref_nodes) != len(cand_nodes):
        return f"node count differs: {len(ref_nodes)} vs {len(cand_nodes)}"
    for key in sorted(set(reference["initializers"]) | set(candidate["initializers"])):
        a = reference["initializers"].get(key)
        b = candidate["initializers"].get(key)
        if a != b:
            return f"initializer {key} differs: {a} vs {b}"
    if reference["unused_initializers"] != candidate["unused_initializers"]:
        return "unused initializers differ"
    if reference.get("overridable_initializers") != candidate.get("overridable_initializers"):
        return "initializers listed as graph inputs (overridable by the caller) differ"
    return None


def load(path):
    with open(path, "rb") as handle:
        data = handle.read(MAX_MODEL_BYTES + 1)
    return canonical_model(data)


def compare_files(reference_path, candidate_path):
    """(identical, message) for two ONNX files."""
    reference, candidate = load(reference_path), load(candidate_path)
    ref_digest = hashlib.sha256(canonical_json(reference)).hexdigest()
    cand_digest = hashlib.sha256(canonical_json(candidate)).hexdigest()
    if ref_digest == cand_digest:
        return True, (f"graph structure identical: {len(reference['nodes'])} nodes, "
                      f"{len(reference['initializers'])} initializers, structural digest {ref_digest}")
    difference = first_difference(reference, candidate) or "canonical forms differ"
    return False, (f"graph structure DIFFERS: {difference}; structural digests "
                   f"{ref_digest} vs {cand_digest}")


# ----------------------------------------------------------------------------
# Self-test (tiny hand-encoded models, no onnx package)
# ----------------------------------------------------------------------------

def _key(number, wire):
    return _varint((number << 3) | wire)


def _varint(value):
    value &= (1 << 64) - 1
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def _len(number, payload):
    return _key(number, WIRE_LEN) + _varint(len(payload)) + payload


def _int(number, value):
    return _key(number, WIRE_VARINT) + _varint(value)


def _str(number, text):
    return _len(number, text.encode())


def _tensor(name, dims, values):
    return (b"".join(_int(1, d) for d in dims) + _int(2, 1) + _str(8, name)
            + _len(9, struct.pack(f"<{len(values)}f", *values)))


def _value_info(name, dims):
    shape = b"".join(_len(1, _int(1, d)) for d in dims)
    return _str(1, name) + _len(2, _len(1, _int(1, 1) + _len(2, shape)))


def _node(op, inputs, outputs, name="", attrs=b""):
    return (b"".join(_str(1, i) for i in inputs) + b"".join(_str(2, o) for o in outputs)
            + _str(3, name) + _str(4, op) + attrs)


def _model(nodes, initializers, inputs, outputs, producer="selftest"):
    graph = (b"".join(_len(1, n) for n in nodes) + _str(2, "g")
             + b"".join(_len(5, t) for t in initializers)
             + b"".join(_len(11, i) for i in inputs) + b"".join(_len(12, o) for o in outputs))
    return _int(1, 7) + _str(2, producer) + _len(7, graph) + _len(8, _int(2, 11))


def _self_test():
    weight = _tensor("w", [2], [1.0, 2.0])
    base = _model([_node("Mul", ["x", "w"], ["y"], "mul0")], [weight],
                  [_value_info("x", [2])], [_value_info("y", [2])])
    renamed = _model([_node("Mul", ["in", "weights"], ["out"], "other")],
                     [_tensor("weights", [2], [1.0, 2.0])],
                     [_value_info("in", [2])], [_value_info("out", [2])], producer="other")
    trigger = _str(1, "value") + _int(20, ATTR_TENSOR) + _len(5, _tensor("", [2], [0.0, 1000.0]))
    trojan = _model([_node("Mul", ["x", "w"], ["m"], "mul0"),
                     _node("Constant", [], ["c"], "c0", _len(5, trigger)),
                     _node("Add", ["m", "c"], ["y"], "add0")],
                    [weight], [_value_info("x", [2])], [_value_info("y", [2])])
    swapped = _model([_node("Mul", ["w", "x"], ["y"], "mul0")], [weight],
                     [_value_info("x", [2])], [_value_info("y", [2])])
    other_op = _model([_node("Add", ["x", "w"], ["y"], "mul0")], [weight],
                      [_value_info("x", [2])], [_value_info("y", [2])])
    bit_flip = _model([_node("Mul", ["x", "w"], ["y"], "mul0")], [_tensor("w", [2], [1.0, 2.0000002])],
                      [_value_info("x", [2])], [_value_info("y", [2])])
    reference = digest_bytes(base)
    checks = [
        ("renamed tensors and nodes keep the digest", digest_bytes(renamed) == reference),
        ("an extra Constant + Add branch changes the digest", digest_bytes(trojan) != reference),
        ("swapped edges change the digest", digest_bytes(swapped) != reference),
        ("another op type changes the digest", digest_bytes(other_op) != reference),
        ("one changed weight changes the digest", digest_bytes(bit_flip) != reference),
    ]
    trigger_changed = trojan.replace(struct.pack("<f", 1000.0), struct.pack("<f", 999.0))
    checks.append(("a changed Constant attribute changes the digest",
                   digest_bytes(trigger_changed) != digest_bytes(trojan)))
    try:
        digest_bytes(_model([_node("Mul", ["x", "w"], ["y"])],
                            [_tensor("w", [2], [1.0, 2.0]) + _len(13, b"")],
                            [_value_info("x", [2])], [_value_info("y", [2])]))
        checks.append(("external data fails closed", False))
    except Unsupported:
        checks.append(("external data fails closed", True))
    # A repeated single-valued (embedded message) field is merged by ONNX Runtime: the digest
    # must refuse it instead of keeping only the last occurrence.
    hidden = _len(1, _node("Constant", [], ["h"], "hidden", _len(5, trigger)))
    repeated = [
        ("graph", base + _len(7, hidden)),
        ("value_info type", _model([_node("Mul", ["x", "w"], ["y"])], [weight],
                                   [_value_info("x", [2]) + _len(2, b"")], [_value_info("y", [2])])),
        ("tensor attribute", _model([_node("Constant", [], ["y"], "c0",
                                           _len(5, trigger + _len(5, _tensor("", [2], [0.0, 0.0]))))],
                                    [], [], [_value_info("y", [2])])),
    ]
    for what, data in repeated:
        try:
            digest_bytes(data)
            checks.append((f"a repeated {what} field fails closed", False))
        except Unsupported as error:
            checks.append((f"a repeated {what} field fails closed", what in str(error)))
    overridable = _model([_node("Mul", ["x", "w"], ["y"], "mul0")], [weight],
                         [_value_info("x", [2]), _value_info("w", [2])], [_value_info("y", [2])])
    checks.append(("an initializer also listed as a graph input changes the digest",
                   digest_bytes(overridable) != reference))
    failed = [name for name, ok in checks if not ok]
    for name, ok in checks:
        print(f"{'ok  ' if ok else 'FAIL'} {name}")
    return 1 if failed else 0


def main(argv):
    try:
        if argv == ["--self-test"]:
            return _self_test()
        if len(argv) == 3 and argv[0] == "--compare":
            identical, message = compare_files(argv[1], argv[2])
            print(message)
            return 0 if identical else 1
        if argv and not any(a.startswith("-") for a in argv):
            for path in argv:
                print(f"{hashlib.sha256(canonical_json(load(path))).hexdigest()}  {path}")
            return 0
    except (Unsupported, UnicodeDecodeError) as error:
        print(f"error: unsupported or malformed ONNX model: {error}", file=sys.stderr)
        return 2
    except OSError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    print("usage: onnx_graph_digest.py MODEL.onnx... | --compare REFERENCE CANDIDATE | --self-test",
          file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
