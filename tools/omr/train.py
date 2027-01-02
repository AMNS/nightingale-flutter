"""Teach the network of the scanner (src/omr/net.rs) with the pages that pages.py makes.

    python train.py FOLDER MINUTES [CHECKPOINT]     goes on from the checkpoint if there is one
"""
import copy
import glob
import itertools
import math
import os
import random
import sys
import time

import cv2
import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

from pages import AREAS, SYMBOLS

cv2.setNumThreads(1)
CROP = 288


class Block(nn.Module):
    """A depthwise and a pointwise convolution, added to what comes in"""
    def __init__(self, n, dilation=1):
        super().__init__()
        self.wide = nn.Conv2d(n, n, 3, padding=dilation, dilation=dilation, groups=n, bias=False)
        self.wide_norm = nn.BatchNorm2d(n)
        self.mix = nn.Conv2d(n, n, 1, bias=False)
        self.norm = nn.BatchNorm2d(n)

    def forward(self, x):
        return x + F.relu(self.norm(self.mix(self.wide_norm(self.wide(x)))))


class Conv(nn.Module):
    def __init__(self, a, b, size, stride=1, groups=1):
        super().__init__()
        self.conv = nn.Conv2d(a, b, size, stride=stride, padding=size // 2, groups=groups, bias=False)
        self.norm = nn.BatchNorm2d(b)

    def forward(self, x):
        return F.relu(self.norm(self.conv(x)))


class Net(nn.Module):
    def __init__(self, widths=(24, 48, 96, 128)):
        super().__init__()
        a, b, c, d = widths
        self.first = Conv(1, a, 5, 2)
        self.at2 = nn.Sequential(Block(a), Block(a))
        self.to4 = Conv(a, b, 3, 2)
        self.at4 = nn.Sequential(Block(b), Block(b), Block(b))
        self.to8 = Conv(b, c, 3, 2)
        self.at8 = nn.Sequential(Block(c), Block(c, 2), Block(c), Block(c, 2))
        self.to16 = Conv(c, d, 3, 2)
        self.at16 = nn.Sequential(Block(d), Block(d, 2), Block(d, 4), Block(d))
        self.back8 = Conv(d, c, 1)
        self.again8 = nn.Sequential(Block(c), Block(c))
        self.back4 = Conv(c, b, 1)
        self.again4 = nn.Sequential(Block(b), Block(b))
        self.back2 = Conv(b, a, 1)
        self.again2 = nn.Sequential(Block(a), Block(a))
        self.out = nn.Conv2d(a, len(SYMBOLS) + len(AREAS), 1)
        nn.init.constant_(self.out.bias[:len(SYMBOLS)], -4.6)

    def forward(self, x):
        up = lambda t: F.interpolate(t, scale_factor=2, mode='nearest')
        x2 = self.at2(self.first(x))
        x4 = self.at4(self.to4(x2))
        x8 = self.at8(self.to8(x4))
        x16 = self.at16(self.to16(x8))
        y = self.again8(x8 + up(self.back8(x16)))
        y = self.again4(x4 + up(self.back4(y)))
        y = self.again2(x2 + up(self.back2(y)))
        return self.out(y)


def worse(page, rng):
    """As it could come from a scanner: 1 is ink"""
    ink = 1 - page.astype(np.float32) / 255
    kind = rng.random()
    if kind < 0.25:
        return ink
    if rng.random() < 0.5:  # Printed with more or less ink, and black and white
        ink = cv2.GaussianBlur(ink, (0, 0), rng.uniform(0.4, 1.1))
        if rng.random() < 0.7:
            ink = ink + cv2.GaussianBlur(np.random.randn(*ink.shape).astype(np.float32), (0, 0), 1) * rng.uniform(0, 0.25)
        ink = np.clip((ink - rng.uniform(0.25, 0.6)) * rng.choice([3, 8, 50]) + 0.5, 0, 1)
    if rng.random() < 0.35:  # Fewer pixels
        k = rng.uniform(0.5, 0.85)
        h, w = ink.shape
        ink = cv2.resize(cv2.resize(ink, None, fx=k, fy=k, interpolation=cv2.INTER_AREA), (w, h),
                         interpolation=rng.choice([cv2.INTER_LINEAR, cv2.INTER_CUBIC, cv2.INTER_NEAREST]))
    if rng.random() < 0.3:  # Dirt and holes
        spots = np.random.rand(*ink.shape) < rng.uniform(0.0002, 0.004)
        spots = cv2.dilate(spots.astype(np.float32), np.ones((rng.choice([1, 2, 2, 3]),) * 2))
        ink = np.where(spots > 0, rng.choice([0, 1, 1]), ink)
    if rng.random() < 0.3:
        ink = ink + np.random.randn(*ink.shape) * rng.uniform(0.01, 0.1)
    if rng.random() < 0.5:
        ink = cv2.GaussianBlur(ink.astype(np.float32), (0, 0), rng.uniform(0.3, 0.9))
    if rng.random() < 0.3:
        ink = ink * rng.uniform(0.6, 1) + rng.uniform(0, 0.12)
    return np.clip(ink, 0, 1).astype(np.float32)


def crop(page, areas, points, rng):
    h, w = page.shape
    n = CROP
    # Somewhere with something in it
    for _ in range(4):
        cx, cy = rng.uniform(0, w), rng.uniform(0, h)
        if len(points) and (np.abs(points[:, 1] - cx) < n / 2).__and__(np.abs(points[:, 2] - cy) < n / 2).any():
            break
    angle = math.radians(rng.gauss(0, 0.6))
    k = rng.uniform(0.93, 1.08)
    kx, ky = k * rng.uniform(0.97, 1.03), k
    ca, sa = math.cos(angle), math.sin(angle)
    m = np.array([[ca * kx, sa * ky, 0], [-sa * kx, ca * ky, 0]], np.float64)
    m[:, 2] = np.array([n / 2, n / 2]) - m[:, :2] @ np.array([cx, cy])
    a = cv2.warpAffine(page, m, (n, n), flags=cv2.INTER_AREA if k < 1 else cv2.INTER_LINEAR, borderValue=255)
    # The same for the map, whose pixels are twice as large
    half = m.copy()
    half[:, 2] = m[:, 2] / 2 + (m[:, :2] @ np.array([0.5, 0.5]) - 0.5) / 2
    b = cv2.warpAffine(areas, half, (n // 2, n // 2), flags=cv2.INTER_NEAREST, borderValue=0)
    if len(points):
        xy = points[:, 1:] @ m[:, :2].T + m[:, 2]
        keep = ((xy > -4) & (xy < n + 4)).all(1)
        points = np.concatenate([points[keep, :1], xy[keep]], 1)
    return a, b, points


def heat(points, n):
    """Small hills where symbols are"""
    out = np.zeros((len(SYMBOLS), n, n), np.float32)
    for c, x, y in points:
        x, y = (x - 0.5) / 2, (y - 0.5) / 2
        x0, y0 = int(round(x)), int(round(y))
        for yy in range(max(0, y0 - 3), min(n, y0 + 4)):
            for xx in range(max(0, x0 - 3), min(n, x0 + 4)):
                v = math.exp(-((xx - x) ** 2 + (yy - y) ** 2) / 2)
                if (xx, yy) == (x0, y0):
                    v = 1.0
                out[int(c), yy, xx] = max(out[int(c), yy, xx], v)
    return out


class Pages(torch.utils.data.IterableDataset):
    def __init__(self, folder, seed):
        self.folder, self.seed = folder, seed

    def __iter__(self):
        info = torch.utils.data.get_worker_info()
        rng = random.Random(self.seed * 100 + (info.id if info else 0))
        np.random.seed(rng.randint(0, 2 ** 31))
        pool = []
        for n in itertools.count():
            if n % 200 == 0:  # More can be made meanwhile.
                files = sorted(glob.glob(f'{self.folder}/*.npz'))
            f = rng.choice(files)
            try:
                d = np.load(f)
                page, areas, points = d['page'], d['areas'], d['points']
            except Exception:
                continue
            h, w = areas.shape
            page = page[:h * 2, :w * 2]
            for _ in range(6):
                a, b, p = crop(page, areas, points, rng)
                pool.append((torch.from_numpy(worse(a, rng))[None], torch.from_numpy(b.astype(np.int64)),
                             torch.from_numpy(heat(p, CROP // 2))))
            if len(pool) >= 96:
                rng.shuffle(pool)
                while len(pool) > 64:
                    yield pool.pop()


WEIGHTS = torch.tensor([0.4, 2.0, 2.0, 2.0, 2.0, 2.0, 0.7, 1.5, 1.0])


def loss_of(out, areas, hills):
    n = len(SYMBOLS)
    logits = out[:, :n]
    p = torch.sigmoid(logits).clamp(1e-5, 1 - 1e-5)
    top = hills.eq(1)
    good = -torch.log(p) * (1 - p) ** 2 * top
    bad = -torch.log(1 - p) * p ** 2 * (1 - hills) ** 4 * ~top
    symbols = (good.sum() + bad.sum()) / top.sum().clamp(min=1)
    return symbols, F.cross_entropy(out[:, n:], areas, weight=WEIGHTS)


def main():
    folder, minutes = sys.argv[1], float(sys.argv[2])
    place = sys.argv[3] if len(sys.argv) > 3 else 'net.pt'
    print(len(glob.glob(f'{folder}/*.npz')), 'pages', flush=True)
    net = Net()
    print(sum(p.numel() for p in net.parameters()), 'weights')
    net = net.to(memory_format=torch.channels_last)
    best = torch.optim.AdamW(net.parameters(), 2e-3, weight_decay=1e-3)
    step = 0
    if os.path.exists(place):
        d = torch.load(place, weights_only=True)
        net.load_state_dict(d['net']); best.load_state_dict(d['opt']); step = d['step']
    high = float(os.environ.get('RATE', '2e-3'))
    start = time.time()
    data = torch.utils.data.DataLoader(Pages(folder, step + 1), batch_size=16, num_workers=1, prefetch_factor=4)
    seen = [0, 0, 0]
    good = copy.deepcopy((net.state_dict(), best.state_dict()))
    for x, areas, hills in data:
        part = (time.time() - start) / 60 / minutes
        if part >= 1:
            break
        rate = high * min(1, (step + 1) / 200) * (0.5 + 0.5 * math.cos(math.pi * part) if 'LAST' in os.environ else 1)
        for g in best.param_groups:
            g['lr'] = rate
        with torch.autocast('cpu', dtype=torch.bfloat16):
            out = net(x.to(memory_format=torch.channels_last))
        a, b = loss_of(out.float(), areas, hills)
        best.zero_grad()
        (a + 2 * b).backward()
        size = nn.utils.clip_grad_norm_(net.parameters(), 2)
        if not torch.isfinite(size):  # Back to where all was well
            print(step, 'not finite', flush=True)
            net.load_state_dict(good[0])
            best.load_state_dict(good[1])
            continue
        best.step()
        step += 1
        seen[0] += a.item(); seen[1] += b.item(); seen[2] += 1
        if step % 50 == 0:
            good = copy.deepcopy((net.state_dict(), best.state_dict()))
            print(step, f'{seen[0] / seen[2]:.3f} {seen[1] / seen[2]:.3f} {(time.time() - start) / 60:.1f} min', flush=True)
            seen = [0, 0, 0]
        if step % 250 == 0:
            torch.save({'net': net.state_dict(), 'opt': best.state_dict(), 'step': step}, place)
    torch.save({'net': net.state_dict(), 'opt': best.state_dict(), 'step': step}, place)


if __name__ == '__main__':
    main()
