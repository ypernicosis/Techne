#!/usr/bin/env python3
"""Cut the hair out of the front portrait as a straight-alpha RGBA card.

    python make_hair_alpha.py --front reference_front.jpg --out hair_front.png

The mask keeps dark pixels in the head/hair region and removes the central
face oval; the face area becomes transparent, so the 3D face can show through
the card. The result is used by `build_portrait_card.py`.
"""
import argparse
import numpy as np
from PIL import Image, ImageFilter


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--front", required=True)
    ap.add_argument("--out", default="hair_front.png")
    ap.add_argument("--threshold", type=float, default=300.0, help="sum RGB below this is hair")
    ap.add_argument("--feather", type=float, default=0.8)
    a = ap.parse_args()
    im = Image.open(a.front).convert("RGB")
    w, h = im.size
    arr = np.asarray(im).astype(np.float32)
    yy, xx = np.mgrid[0:h, 0:w]
    lum = arr[:, :, 0] + arr[:, :, 1] + arr[:, :, 2]
    face = (((xx / w - 0.50) / 0.25) ** 2 + ((yy / h - 0.43) / 0.30) ** 2) < 1.0
    hair = (lum < a.threshold) & ((yy / h) < 0.58) & (~face)
    mask = Image.fromarray((hair * 255).astype(np.uint8))
    mask = mask.filter(ImageFilter.MaxFilter(3)).filter(ImageFilter.GaussianBlur(a.feather))
    alpha = np.asarray(mask)
    rgba = np.dstack([arr.astype(np.uint8), alpha]).astype(np.uint8)
    Image.fromarray(rgba, "RGBA").save(a.out)
    print(a.out, "opaque", round(float((alpha > 128).mean()), 3))


if __name__ == "__main__":
    main()
