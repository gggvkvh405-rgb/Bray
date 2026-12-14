/*
 * ByAzen — Engine choice decision matrix (ТЗ §0, Этап 0 "проверяемый прототип
 * выбора движка").
 *
 * Это НЕ попытка запустить CEF/WebView2 в sandbox (нет дисплея/тулчейна/сети к
 * бинарникам). Это воспроизводимый, фактографический скоринг трёх вариантов
 * против чек-листа паритета и безопасности, выведенного из ТЗ и аудита текущего
 * кода. Запуск:
 *     node tools/engine-decision/score.mjs
 *
 * Каждый критерий: weight (1..3) + оценка каждого варианта (0..3):
 *   0 = отсутствует, 1 = частично/рискованно, 2 = хорошо, 3 = полностью.
 * Источники оценок — документированные возможности CEF / WebView2 и фактический
 * аудит текущего iframe+proxy продукта (см. docs/rust-port/*).
 */
const CRITERIA = [
  { id: 'site_isolation', w: 3, label: 'Изоляция сайтов / безопасность',
    cef: 3, webview2: 3, iframe: 0,
    note: 'iframe+proxy отдаёт чужой HTML с origin приложения → нет изоляции (threat A1).' },
  { id: 'rendering', w: 3, label: 'Корректный рендеринг сайтов (настоящий движок)',
    cef: 3, webview2: 3, iframe: 1,
    note: 'iframe+proxy ломает auth/CSP/SW множества сайтов.' },
  { id: 'tabs_windowing', w: 3, label: 'Вкладки и окна',
    cef: 3, webview2: 2, iframe: 3,
    note: 'WebView2: одна WebView на окно; multi-tab требует нескольких контроллеров.' },
  { id: 'private_context', w: 3, label: 'Приватные / ephemeral контексты',
    cef: 3, webview2: 1, iframe: 0,
    note: 'CEF incognito context; WebView2 не даёт чистой эфемерной изоляции из коробки.' },
  { id: 'downloads', w: 3, label: 'Центр загрузок (pause/resume/history)',
    cef: 3, webview2: 2, iframe: 0,
    note: 'iframe: загрузок нет вовсе.' },
  { id: 'permissions', w: 2, label: 'Система разрешений сайтов',
    cef: 3, webview2: 2, iframe: 0,
    note: 'CEF permission handler; WebView2 PermissionRequested.' },
  { id: 'extensions_mv3', w: 3, label: 'Chrome Extensions (MV3) — дифференциатор',
    cef: 2, webview2: 0, iframe: 0,
    note: 'CEF: расширения частично, SW ограничены; WebView2: нативно НЕТ.' },
  { id: 'print_find_zoom', w: 2, label: 'Печать / поиск по странице / зум / devtools',
    cef: 3, webview2: 2, iframe: 0,
    note: 'iframe: только базовая навигация.' },
  { id: 'process_model', w: 2, label: 'Процессная модель / стабильность',
    cef: 3, webview2: 3, iframe: 1,
    note: 'iframe: всё в одном renderer-origin.' },
  { id: 'binary_size', w: 1, label: 'Размер поставки / канал обновлений',
    cef: 1, webview2: 3, iframe: 3,
    note: 'CEF ~150 МБ встроенного Chromium; WebView2 — системный рантайм.' },
  { id: 'licensing_port', w: 2, label: 'Лицензия / переносимость (Win→Lin/mac)',
    cef: 2, webview2: 2, iframe: 3,
    note: 'CEF/Chromium BSD, кроссплатформенный; WebView2 эффективно Windows.' },
  { id: 'rust_shell_fit', w: 2, label: 'Соответствие Rust-native оболочке',
    cef: 2, webview2: 3, iframe: 3,
    note: 'CEF требует небольшого C++ адаптера (ТЗ §0.1 разрешает).' },
  { id: 'prototype_parity_in_sandbox', w: 1, label: 'Паритет доказан прототипом здесь',
    cef: 0, webview2: 0, iframe: 0,
    note: 'Ни один движок не собирается/запускается в этом sandbox (нет cargo/дисплея).' },
];

function score(opt) {
  let total = 0, max = 0;
  for (const c of CRITERIA) { total += c.w * c[opt]; max += c.w * 3; }
  return { total, max, pct: +((total / max) * 100).toFixed(1) };
}

const cef = score('cef'), wv2 = score('webview2'), iframe = score('iframe');
const rows = [
  ['CEF (рекомендуется)', cef],
  ['Tauri + WebView2', wv2],
  ['Текущий iframe+proxy', iframe],
];

console.log('\n=== ByAzen: матрица выбора движка ===\n');
console.log('Критерий'.padEnd(46), 'CEF'.padStart(4), 'WV2'.padStart(4), 'iframe'.padStart(7), ' w');
for (const c of CRITERIA) {
  console.log(
    c.label.padEnd(46),
    String(c.cef).padStart(4), String(c.webview2).padStart(4), String(c.iframe).padStart(7),
    ' ' + c.w
  );
}
console.log('\nИтог (взвешенно, % от максимума):');
for (const [name, s] of rows) {
  console.log(`  ${name.padEnd(24)} ${s.total}/${s.max}  (${s.pct}%)`);
}

// Рекомендация
const winner = rows.reduce((a, b) => (b[1].total > a[1].total ? b : a));
console.log('\n>>> РЕКОМЕНДАЦИЯ:', winner[0],
  `(превосходит ближайшего конкурента на ${winner[1].total - rows.filter(r=>r!==winner).reduce((m,r)=>Math.max(m,r[1].total),0)} очков)`);

const reasons = [];
if (iframe.pct < 35) reasons.push('текущий iframe+proxy дисквалифицирован: нет изоляции сайтов, приватных контекстов, загрузок, расширений, разрешений (threat-model A1–A4)');
if (wv2.total - cef.extensions_mv3 * 3 < 0) {} // noop guard
if (CRITERIA.find(c=>c.id==='extensions_mv3').webview2 === 0) reasons.push('WebView2 не поддерживает Chrome Extensions нативно → непаритет по ТЗ §2.6');
if (CRITERIA.find(c=>c.id==='private_context').webview2 <= 1) reasons.push('WebView2 не даёт чистой эфемерной приватной изоляции из коробки');
if (cef.pct >= 70) reasons.push('CEF единственный вариант, способный закрыть extension+private+downloads паритет ТЗ');

console.log('\nОбоснование:');
for (const r of reasons) console.log('  • ' + r);
console.log('\nОговорки:');
console.log('  • MV3 Service Workers в CEF могут быть неполными — требует прототипа на Windows (ТЗ §0.2).');
console.log('  • Сборка/запуск CEF-прототипа вне этого sandbox: нужны Windows + дисплей + CEF runtime.');
console.log('  • Текущий iframe+proxy НЕ является браузером в смысле ТЗ — заменяется движком.\n');
