import { comparison, differences, escape as esc, type Catalog, type Game, type Run } from './model.ts'
import { badge, date, download, el, empty, icon, number, options, profile, runtime } from './ui.ts'

const newRun = `<button data-create class="primary">${icon('plus')}新建实验</button>`

function configLabel(run: Run, game: Game) {
  const name = profile(game, run.profile)
  return run.digest ? `${name} · ${run.digest.slice(0, 10)}` : name
}

function label(run: Run, game: Game) {
  return `${configLabel(run, game)} · ${run.seed} · ${date(run.created)}`
}

export function historyView(root: HTMLElement, game: Game, runs: Run[], pinned: string) {
  if (!runs.length) {
    root.innerHTML = empty('还没有实验记录', game.name + ' 的本地记录会显示在这里。', newRun)
    return
  }
  root.innerHTML = `<section class="panel records">
    <header><h1>实验记录</h1><span id="count" role="status"></span>
      <input type="search" placeholder="搜索种子、配置或结果" aria-label="搜索实验">
    </header>
    <div id="results"></div>
  </section>`
  const input = el<HTMLInputElement>('input', root)
  function filter() {
    const query = input.value.trim().toLowerCase()
    const list = runs.filter(r => [label(r, game), r.profile, r.digest, r.result, r.engine, r.id].join(' ').toLowerCase().includes(query))
    el('#count').textContent = list.length + ' 份'
    el('#results').innerHTML = list.map(r => `<article>
      <div class="record"><h3>${esc(configLabel(r, game))} ${badge(r)}</h3>
        <p>种子 ${r.seed}　·　${date(r.created)}</p></div>
      <div><strong>${esc(r.result)}</strong><p>${r.steps} 步　·　${runtime(r.durationMs)}</p></div>
      <div class="row-actions">
        <button data-pin="${esc(r.id)}" aria-pressed="${r.id === pinned}">${icon('pin')}${r.id === pinned ? '已设基准' : '设为基准'}</button>
        <button data-open="${esc(r.id)}">查看回放 ${icon('arrow')}</button>${download(r)}
      </div></article>`).join('') || '<p class="no-match">未找到匹配的实验。</p>'
  }
  input.oninput = filter
  filter()
}

function reportsView(catalog: Catalog, game: Game) {
  const rows = catalog.reports?.filter(r => r.game === game.id) ?? []
  if (!rows.length) return ''
  return `<section class="panel engines benchmarks">
    <header><h2>批量基准报告</h2><span>${rows.length} 份</span></header>
    <p>来自本地 artifacts/benchmarks。换席对照按候选方统计，净送出差为双方实发之差，进程峰值包含两席。达到时限的对局单列。跨批次比较前请核对种子、线程和搜索预算。</p>
    ${rows.map(r => `<article>
      <div><h3>${esc(r.title)}</h3><p>${esc(r.id)} · ${esc(r.engine)}</p></div>
      <dl>${Object.entries(r.metrics).map(([key, value]) =>
        `<div><dt>${esc(key)}</dt><dd>${number(value)}</dd></div>`).join('')}</dl>
    </article>`).join('')}
  </section>`
}

export function compareView(
  root: HTMLElement, game: Game, runs: Run[], pinned: string, challenger: string,
  catalog: Catalog, update: (baseline: string, target: string) => void,
) {
  const { base, other } = comparison(runs, game.id, pinned, challenger)
  if (!base || !other) {
    root.innerHTML = empty('需要两份实验记录', game.name + ' 下再运行一份实验即可对比。', newRun) + reportsView(catalog, game)
    return
  }

  function picker(title: string, run: Run, name: string) {
    const items = runs.map(r => ({ id: r.id, name: label(r, game) }))
    return `<section class="panel pick ${name}">
      <header><h2>${title}</h2><button data-open="${esc(run.id)}">查看回放 ${icon('arrow')}</button></header>
      <select id="${name}" aria-label="${title}">${options(items, run.id)}</select>
      <strong>${esc(run.result)}</strong> ${badge(run)}
      <p>${run.profile === 'imported' ? '复验引擎' : '引擎'} ${esc(run.engine)}　·　${esc(run.id)}</p>
    </section>`
  }

  const rows = differences(base.metrics, other.metrics)
  if (base.durationMs !== null && other.durationMs !== null) {
    rows.push({ key: '实际耗时 (ms)', left: base.durationMs, right: other.durationMs, delta: other.durationMs - base.durationMs })
  }
  const notes = [
    base.seed !== other.seed && '种子不同',
    (base.profile !== other.profile || base.digest !== other.digest) && '配置不同',
    (base.profile === 'imported' || other.profile === 'imported') && '导入回放的原始引擎和耗时未知',
    base.engine !== other.engine && '复验引擎不同',
    (!base.verified || !other.verified) && '有记录未经复验',
  ].filter(Boolean).join('、')

  root.innerHTML = `<div class="pickers">${picker('基准实验', base, 'baseline')}${picker('对照实验', other, 'target')}</div>
    <section class="panel comparison">
      <header><h1>指标对比</h1><span>同游戏 · 单局</span></header>
      <p>${notes ? notes + '。' : ''}差值按对照减去基准计算。单局差异不能说明胜率变化。</p>
      <table>
        <thead><tr><th>指标</th><th>基准</th><th>对照</th><th>差值</th></tr></thead>
        <tbody>${rows.map(({ key, left, right, delta }) =>
          `<tr><th>${esc(key)}</th><td>${number(left)}</td><td>${number(right)}</td>
          <td>${delta === null ? '—' : (delta > 0 ? '+' : '') + number(delta)}</td></tr>`).join('')}</tbody>
      </table>
    </section>
    ${reportsView(catalog, game)}`
  const a = el<HTMLSelectElement>('#baseline')
  const b = el<HTMLSelectElement>('#target')
  a.onchange = () => update(a.value, b.value === a.value ? base.id : b.value)
  b.onchange = () => update(a.value === b.value ? other.id : a.value, b.value)
}

export function engineView(root: HTMLElement, game: Game, catalog: Catalog, runs: Run[]) {
  root.innerHTML = `<section class="panel engines">
    <header><h1>本地引擎</h1><span>${esc(game.name)}</span></header>
    <p>版本 ${esc(catalog.version)}　·　引擎 ${esc(catalog.engine)}</p>
    ${game.profiles.map(p => {
      const latest = runs.find(r => r.profile === p.id)
      return `<article>
        <div><h2>${esc(p.name)}</h2><p>${esc(p.description)}</p><code>${esc(p.id)}</code></div>
        <div class="row-actions">
          ${latest ? `<button data-open="${esc(latest.id)}">最近回放</button>` : ''}
          <button class="primary" data-create="${esc(p.id)}">${icon('play')}运行</button>
        </div>
      </article>`
    }).join('') || '<p>本游戏暂未提供可运行的配置。</p>'}
  </section>`
}
