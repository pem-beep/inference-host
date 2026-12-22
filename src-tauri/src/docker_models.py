"""Storage helper run inside NInfer. Arguments are data, never shell code."""
import hashlib
import json
import os
from pathlib import Path
import stat
import sys
import time


def model_path(directory, name):
    if (not name or any(c in name for c in '/\\:\x00\n\r')
            or not name.lower().endswith('.ninfer')):
        raise ValueError('Expected a plain .ninfer filename')
    return directory / name


def regular(path):
    return stat.S_ISREG(path.lstat().st_mode)


def report(stage, done=0, total=0):
    print(json.dumps(dict(stage=stage, done=done, total=total)), flush=True)


def digest(path, stage):
    total = path.stat().st_size
    done = 0
    value = hashlib.sha256()
    last = 0
    with path.open('rb') as source:
        while chunk := source.read(8 * 1024 * 1024):
            value.update(chunk)
            done += len(chunk)
            if time.monotonic() - last >= .5:
                report(stage, done, total)
                last = time.monotonic()
    report(stage, done, total)
    return total, value.hexdigest()


def copy_file(source, destination, stage):
    total = source.stat().st_size
    done = 0
    last = 0
    with destination.open('xb') as output, source.open('rb') as stream:
        while chunk := stream.read(8 * 1024 * 1024):
            output.write(chunk)
            done += len(chunk)
            if time.monotonic() - last >= .5:
                report(stage, done, total)
                last = time.monotonic()
        output.flush()
        os.fsync(output.fileno())
    report(stage, done, total)


def publish(source, destination):
    # Atomic exclusive publication: never overwrite an existing model.
    os.link(source, destination)
    source.unlink()


def main(args, models=Path('/models'), source=Path('/source/artifact'), windows=Path('/windows')):
    action = args[0]
    if action == 'list':
        rows = []
        for entry in models.iterdir():
            if entry.name.lower().endswith('.ninfer') and regular(entry):
                info = entry.stat()
                rows.append(dict(name=entry.name, size=info.st_size, stamp=str(info.st_mtime_ns)))
        print(json.dumps(sorted(rows, key=lambda row: row['name'])))
        return
    target = model_path(models, args[1])
    if action == 'check':
        if not regular(target):
            raise ValueError('Docker model is not a regular file')
        return
    if action == 'remove':
        info = target.lstat()
        if not stat.S_ISREG(info.st_mode) or str(info.st_size) != args[2] or str(info.st_mtime_ns) != args[3]:
            raise ValueError('Model changed since it was listed. Refresh before removing.')
        target.unlink()
        report('Removed Docker copy')
        return
    if action != 'add':
        raise ValueError('Unknown action')
    local = model_path(windows, args[1])
    partial = target.with_name(target.name + '.copying')
    local_partial = local.with_name(local.name + '.copying')
    for path in (target, partial, local_partial):
        if os.path.lexists(path):
            raise ValueError('Destination already exists: ' + str(path))
    if not source.is_file() or source.stat().st_size == 0:
        raise ValueError('Select a nonempty .ninfer artifact')
    if os.path.lexists(local) and not regular(local):
        raise ValueError('Windows destination must be a regular file')
    # Failed operations retain partial files for inspection, never launch them.
    expected = digest(source, 'Reading source SHA-256')
    if local.exists():
        if digest(local, 'Verifying Windows copy') != expected:
            raise ValueError('A different Windows model already uses that filename')
    else:
        copy_file(source, local_partial, 'Copying to Windows model folder')
        if digest(local_partial, 'Verifying Windows copy') != expected:
            raise ValueError('Windows copy verification failed')
        publish(local_partial, local)
    copy_file(source, partial, 'Copying to Docker')
    if digest(partial, 'Verifying Docker SHA-256') != expected:
        raise ValueError('Docker copy verification failed; partial file retained')
    publish(partial, target)
    report('Verified and added ' + args[1])


if __name__ == '__main__':
    try:
        main(sys.argv[1:])
    except Exception as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
