"""Write a checkpoint of train.py as assets/omr/net.bin: a byte for each weight, and a scale for each row of them.

    python export.py CHECKPOINT assets/omr/net.bin
"""
import struct
import sys

import numpy as np
import torch

from train import Block, Conv, Net


def conv(out, weight, bias):
    for w, b in zip(weight, bias):
        scale = max(float(np.abs(w).max()) / 127, 1e-12)
        out.write(struct.pack('<ff', float(b), scale))
        out.write(np.clip(np.round(w / scale), -127, 127).astype(np.int8).tobytes())


def joined(c, norm):
    """The weights and biases of a convolution with the normalization after it"""
    by = norm.weight / torch.sqrt(norm.running_var + norm.eps)
    return (c.weight * by[:, None, None, None]).detach().numpy(), (norm.bias - norm.running_mean * by).detach().numpy()


def main():
    d = torch.load(sys.argv[1], weights_only=True)
    widths = [d['net'][k].shape[0] for k in ('first.conv.weight', 'to4.conv.weight', 'to8.conv.weight', 'to16.conv.weight')]
    net = Net(widths)
    net.load_state_dict(d['net'])
    with open(sys.argv[2], 'wb') as out:
        out.write(struct.pack('<4f', *widths))
        for part in net.children():
            for m in part if isinstance(part, torch.nn.Sequential) else [part]:
                if isinstance(m, Block):
                    conv(out, *joined(m.wide, m.wide_norm))
                    conv(out, *joined(m.mix, m.norm))
                elif isinstance(m, Conv):
                    conv(out, *joined(m.conv, m.norm))
                else:
                    conv(out, m.weight.detach().numpy(), m.bias.detach().numpy())
    print('after', d['step'], 'steps')


if __name__ == '__main__':
    main()
