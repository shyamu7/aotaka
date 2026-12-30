"""Check static evidence links in matrix.md. No engine execution or network I/O."""
import argparse
from pathlib import Path
import re
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TOPICS = set("""设计理念 项目结构 接口设计 数据结构 落点生成 搜索系统 评价系统
战术系统 对战系统 决策系统 配置系统 兵法系统 时间管理 性能优化 训练系统 实验体系
调试体系 工程工具 游戏规则""".split())
SOURCES = {"cc", "cc2", "clys", "nana", "kasugai", "zetris", "sold", "zxcl"}
LINK = re.compile(r"\[([^\]]+)\]\(([^)]+)\)")
REMOTE = re.compile(r"https://github.com/([\w.-]+/[\w.-]+)/blob/([a-f0-9]{40})/(.+)#L([1-9]\d*)")


def check_upstream(directory, source, revision, path, number):
    repo = directory / source
    head = subprocess.check_output(["git", "-C", str(repo), "rev-parse", "HEAD"], text=True)
    if head.strip() != revision:
        raise ValueError(f"{source} expected {revision}, found {head.strip()}")
    # Inspect the pinned object so an uncommitted local edit cannot move an anchor.
    data = subprocess.check_output(["git", "-C", str(repo), "show", f"{revision}:{path}"])
    if int(number) > len(data.splitlines()):
        raise ValueError(f"{source}/{path} has no line {number}")


def check(directory):
    pins, topics, ids = {}, set(), []
    local = upstream = regressions = 0
    for line_no, line in enumerate((HERE / "matrix.md").read_text(encoding="utf-8").splitlines(), 1):
        cells = [item.strip() for item in line.strip("|").split("|")]
        source = cells[0].split(" · ")[0]
        row = cells[0].isdigit()
        if row:
            if len(cells) != 5 or not LINK.search(cells[2]) or not LINK.search(cells[4]):
                raise ValueError(f"line {line_no} requires implementation and regression links")
            ids.append(int(cells[0]))
            topics.add(cells[1])
        for label, href in LINK.findall(line):
            if href.startswith("https://"):
                match = REMOTE.fullmatch(href)
                if not match or source not in SOURCES:
                    raise ValueError(f"line {line_no} requires a pinned source link")
                repo, sha, path, number = match.groups()
                if pins.setdefault(source, (repo, sha)) != (repo, sha):
                    raise ValueError(f"inconsistent pins for {source}")
                if directory:
                    check_upstream(directory, source, sha, path, number)
                upstream += 1
                continue
            target = (HERE / href).resolve()
            if not target.is_relative_to(ROOT) or not target.is_file():
                raise ValueError(f"line {line_no} broken path {href}")
            local += 1
            if target.suffix not in {".rs", ".py"} or label.endswith(".py"):
                continue
            code = target.read_text(encoding="utf-8")
            if not re.search(rf"\b(?:fn|def)\s+{re.escape(label)}\b", code):
                raise ValueError(f"line {line_no} missing {label} in {href}")
            if row and (label, href) in LINK.findall(cells[4]):
                regressions += 1
    if set(pins) != SOURCES or len(set(pins.values())) != len(SOURCES):
        raise ValueError(f"expected eight unique sources, found {list(pins)}")
    if topics != TOPICS or ids != list(range(1, len(ids) + 1)):
        raise ValueError(f"check row numbering or dimensions {topics ^ TOPICS}")
    status = "pins and lines checked" if directory else "link format only"
    print(f"{len(ids)} rows, {len(topics)} topics, {local} local links including "
          f"{regressions} regression references, {len(pins)} sources, {upstream} upstream links ({status})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path, help="parent of the eight local upstream checkouts")
    check(parser.parse_args().upstream)
