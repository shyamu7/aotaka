"""Local worktree snapshots. Copy source, optional experiment assets, then verify.

No staging or branch switching. Do not follow links out of a checkout. Only run
on a trusted local project. Snapshots may include private data, never publish.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

SKIP = {'.git', 'node_modules', '__pycache__', '.DS_Store', '.venv', '.cargo',
        'toolchain', 'test-prefix', 'incremental', '.fingerprint', 'deps'}
BUILD = {'debug', 'doc', 'tmp', 'CACHEDIR.TAG', '.rustc_info.json'}
KEEP = {'aotaka', 'aotaka.exe', 'aotaka.wasm', 'aotaka_jstris.wasm', 'aotaka.dylib',
        'libaotaka.dylib', 'libaotaka.so'}
KEEP |= {name.replace("aotaka", old) for old in ("goshawk", "tetrisbot") for name in KEEP}

def git(root, *args):
    return subprocess.check_output(['git', '-C', root, *args]).decode().rstrip('\n')


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def sources(root):
    names = git(root, 'ls-files', '-z', '--cached', '--others', '--exclude-standard')
    for name in sorted(set(names.split('\0')) - {''}):
        f = root / name
        if f.is_symlink():
            raise ValueError(f'source link requires manual review: {name}')
        if f.is_file():
            yield f


def assets(target):
    if not target.is_dir() or target.is_symlink():
        return
    for base, dirs, files in os.walk(target):
        path = Path(base)
        exclude = SKIP | (BUILD if path == target else set())
        dirs[:] = sorted(d for d in dirs if d not in exclude and not (path / d).is_symlink())
        for name in sorted(files):
            if name in exclude or name.startswith('.env') or name.endswith(('.pyc', '.pem', '.key')):
                continue
            if path.name == 'release' and name not in KEEP and name.endswith(('.d', '.rlib', '.rmeta')):
                continue
            f = path / name
            if not f.is_symlink() and f.is_file():
                yield f


def copy_files(root, out, paths):
    by_folder = {}
    for f in paths:
        by_folder.setdefault(f.parent, []).append(f)
    for parent, files in by_folder.items():
        dest = out / parent.relative_to(root)
        dest.mkdir(parents=True, exist_ok=True)
        for i in range(0, len(files), 128):
            batch = files[i:i + 128]
            if sys.platform == 'darwin':
                # Independent copy-on-write files on APFS, never hard links.
                subprocess.run(['/bin/cp', '-cp', *batch, dest], check=True)
            else:
                for f in batch:
                    shutil.copy2(f, dest)


def verify(out):
    count = size = 0
    with (out / 'files.jsonl').open() as index:
        for line in index:
            name, length, expected = json.loads(line)
            f = out / 'data' / name
            if (not f.resolve().is_relative_to((out / 'data').resolve()) or
                    f.is_symlink() or f.stat().st_size != length or digest(f) != expected):
                raise ValueError(f'checksum mismatch: {name}')
            count += 1
            size += length
    meta = json.loads((out / 'manifest.json').read_text())
    if (count, size, digest(out / 'files.jsonl')) != (meta['count'], meta['bytes'], meta['index']):
        raise ValueError('incomplete index')
    print(f'{out.name}: {count} files, {size} bytes, verified', flush=True)


def snapshot(root, out, kind):
    root, out = root.resolve(), out.resolve()
    if git(root, 'rev-parse', '--show-toplevel') != str(root):
        raise ValueError('expected worktree root')
    if out.is_relative_to(root / 'target'):
        raise ValueError('cannot write under target')
    meta = dict(head=git(root, 'rev-parse', 'HEAD'), branch=git(root, 'branch', '--show-current'),
                status=git(root, 'status', '--porcelain', '-uall').splitlines(), kind=kind)
    files = list(sources(root) if kind == 'source' else assets(root / 'target'))
    if any(out.is_relative_to(f) or f.is_relative_to(out) for f in files):
        raise ValueError('snapshot overlaps input')
    out.mkdir(mode=0o700, parents=True, exist_ok=False)
    size = 0
    with (out / 'files.jsonl').open('x') as index:
        for f in files:
            length = f.stat().st_size
            size += length
            print(json.dumps([str(f.relative_to(root)), length, digest(f)]), file=index)
    copy_files(root, out / 'data', files)
    meta.update(count=len(files), bytes=size, index=digest(out / 'files.jsonl'))
    (out / 'manifest.json').write_text(json.dumps(meta, indent=2) + '\n')
    verify(out)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('kind', choices=['source', 'assets', 'verify'])
    p.add_argument('out', type=Path)
    p.add_argument('--root', type=Path, default=Path.cwd())
    args = p.parse_args()
    if args.kind == 'verify':
        verify(args.out)
    else:
        snapshot(args.root, args.out, args.kind)


if __name__ == '__main__':
    main()
