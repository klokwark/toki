#!/usr/bin/env python3
"""Convert glTF models (Poly Haven, CC0) into the game's compact mesh format + a JPEG texture.

usage:
    convert_models.py model <in.gltf> <out_prefix> [texture_px=512] [crop]
      crop: keep only triangles inside a box of the normalized model, e.g. "z>0.31"
      (axis, > or <, value; several joined by commas)
    convert_models.py sky <equirect.jpg> <out.jpg> [width=4096]

Mesh file (<out_prefix>.mesh, little endian):
    b"TMSH", u32 version=1, u32 vertex count, u32 index count,
    f32 bbox[6] (min xyz, max xyz),
    vertices: f32 x y z, nx ny nz, u v  (32 bytes each), indices: u32.
Node transforms are applied; the model is centred on its bounding box and scaled so its
largest side is 1. The texture is the base colour map (<out_prefix>.jpg).
"""
import json
import os
import struct
import sys

import numpy as np
from PIL import Image

COMP = {5126: np.float32, 5123: np.uint16, 5125: np.uint32, 5121: np.uint8}
NCOMP = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


def accessor(gl, bins, i):
    a = gl["accessors"][i]
    bv = gl["bufferViews"][a["bufferView"]]
    buf = bins[bv.get("buffer", 0)]
    off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
    dt = np.dtype(COMP[a["componentType"]])
    n = NCOMP[a["type"]]
    stride = bv.get("byteStride", 0)
    if stride and stride != dt.itemsize * n:
        raw = np.frombuffer(buf, dtype=np.uint8, count=stride * a["count"], offset=off).reshape(a["count"], stride)
        arr = raw[:, : dt.itemsize * n].copy().view(dt).reshape(a["count"], n)
    else:
        arr = np.frombuffer(buf, dtype=dt, count=a["count"] * n, offset=off).reshape(a["count"], n)
    return arr.astype(np.float64 if dt == np.float32 else np.int64)


def node_matrix(nd):
    if "matrix" in nd:
        return np.array(nd["matrix"], dtype=np.float64).reshape(4, 4).T
    t = np.array(nd.get("translation", [0, 0, 0]), dtype=np.float64)
    r = nd.get("rotation", [0, 0, 0, 1])
    s = np.array(nd.get("scale", [1, 1, 1]), dtype=np.float64)
    x, y, z, w = r
    rot = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])
    m = np.eye(4)
    m[:3, :3] = rot * s
    m[:3, 3] = t
    return m


def model(src, out, tex_px=512, crop=""):
    gl = json.load(open(src))
    base = os.path.dirname(src)
    bins = [open(os.path.join(base, b["uri"]), "rb").read() for b in gl["buffers"]]
    P, N, U, I = [], [], [], []
    count = 0

    def walk(ni, parent):
        nonlocal count
        nd = gl["nodes"][ni]
        m = parent @ node_matrix(nd)
        if "mesh" in nd:
            for pr in gl["meshes"][nd["mesh"]]["primitives"]:
                at = pr["attributes"]
                pos = accessor(gl, bins, at["POSITION"])
                nrm = accessor(gl, bins, at["NORMAL"]) if "NORMAL" in at else np.zeros_like(pos)
                uv = accessor(gl, bins, at["TEXCOORD_0"]) if "TEXCOORD_0" in at else np.zeros((len(pos), 2))
                idx = accessor(gl, bins, pr["indices"]).reshape(-1) if "indices" in pr else np.arange(len(pos))
                ph = np.c_[pos, np.ones(len(pos))] @ m.T
                nm = nrm @ np.linalg.inv(m[:3, :3]).T
                nm /= np.maximum(np.linalg.norm(nm, axis=1, keepdims=True), 1e-9)
                P.append(ph[:, :3])
                N.append(nm)
                U.append(uv)
                I.append(idx + count)
                count += len(pos)
        for c in nd.get("children", []):
            walk(c, m)

    scene = gl["scenes"][gl.get("scene", 0)]
    for ni in scene["nodes"]:
        walk(ni, np.eye(4))
    P = np.vstack(P)
    N = np.vstack(N)
    U = np.vstack(U)
    I = np.concatenate(I)
    lo, hi = P.min(0), P.max(0)
    c = (lo + hi) / 2
    k = 1.0 / (hi - lo).max()
    P = (P - c) * k
    if crop:
        tri = I.reshape(-1, 3)
        keep = np.ones(len(tri), dtype=bool)
        for cond in crop.split(","):
            ax = "xyz".index(cond[0])
            v = float(cond[2:])
            vals = P[tri][:, :, ax]
            keep &= (vals > v).all(1) if cond[1] == ">" else (vals < v).all(1)
        tri = tri[keep]
        used = np.unique(tri)
        remap = -np.ones(len(P), dtype=np.int64)
        remap[used] = np.arange(len(used))
        P, N, U = P[used], N[used], U[used]
        I = remap[tri].reshape(-1)
        lo, hi = P.min(0), P.max(0)
        c = (lo + hi) / 2
        P = (P - c) / (hi - lo).max()
    lo, hi = P.min(0), P.max(0)
    with open(out + ".mesh", "wb") as f:
        f.write(b"TMSH")
        f.write(struct.pack("<III", 1, len(P), len(I)))
        f.write(struct.pack("<6f", *lo, *hi))
        f.write(np.c_[P, N, U].astype("<f4").tobytes())
        f.write(I.astype("<u4").tobytes())
    # Base colour texture.
    mat = gl["materials"][0] if gl.get("materials") else {}
    ti = mat.get("pbrMetallicRoughness", {}).get("baseColorTexture", {}).get("index")
    if ti is not None:
        img = gl["images"][gl["textures"][ti]["source"]]
        im = Image.open(os.path.join(base, img["uri"])).convert("RGB")
        im = im.resize((tex_px, tex_px), Image.LANCZOS)
        im.save(out + ".jpg", quality=88)
    print(f"{os.path.basename(out)}: {len(P)} vertices, {len(I) // 3} triangles, {os.path.getsize(out + '.mesh') / 1e3:.0f} KB")


def sky(src, out, width=4096, black=0.30, gamma=1.6):
    """Night grade baked in: the tonemapped preview is hazy and bright; drop the haze below
    `black`, then a gamma that keeps the Milky Way and stars."""
    im = Image.open(src).convert("RGB")
    im = im.resize((width, width // 2), Image.LANCZOS)
    a = np.asarray(im).astype(np.float32) / 255.0
    # The source has town lights on the horizon: pull that band down so it doesn't flare.
    v = (np.arange(a.shape[0]) + 0.5) / a.shape[0]
    band = np.exp(-((v - 0.485) / 0.035) ** 2)[:, None]
    lum = a.mean(2)
    a = a * (1.0 - 0.75 * band * np.clip((lum - 0.4) * 3.0, 0.0, 1.0))[:, :, None]
    a = np.clip((a - black) / (1.0 - black), 0.0, 1.0) ** gamma
    Image.fromarray((a * 255.0 + 0.5).astype(np.uint8)).save(out, quality=92)
    print(f"sky: {im.size} {os.path.getsize(out) / 1e6:.1f} MB")


if __name__ == "__main__":
    if sys.argv[1] == "model":
        model(sys.argv[2], sys.argv[3], int(sys.argv[4]) if len(sys.argv) > 4 else 512, sys.argv[5] if len(sys.argv) > 5 else "")
    else:
        sky(sys.argv[2], sys.argv[3], int(sys.argv[4]) if len(sys.argv) > 4 else 4096)
