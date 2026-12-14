# Benchmark baseline — Этап 0 (ТЗ §6)

## Методика (ТЗ §6.1)
Цель Этапа 0 — зафиксировать **воспроизводимый** baseline текущего продукта, чтобы
позже сравнивать Rust-версию на одинаковых сценариях и оборудовании.

- Харнесс: `benchmarks/baseline/run-baseline.mjs` (только Node built-ins).
- Запускает `server.js` на `127.0.0.1:<PORT>`, ждёт готовности, измеряет:
  - cold start (spawn → первый 200 на `/`);
  - локальные эндпоинты: `GET /` (index.html), `GET /spa/route` (SPA fallback);
  - внешние эндпоинты: `/api/search`, `/api/suggest`, `/api/weather`, `/proxy`
    (проверка failure-mode латентности, т.к. в sandbox нет исходящей сети);
  - RSS процесса сервера (`/proc/<pid>/status`).
- Статистика: min/max/mean/p50/p95 по N итерациям.
- Результаты пишутся в `benchmarks/baseline/results/<date>.json`.

Запуск:
```bash
npm install --ignore-scripts        # нужен только express
PORT=3182 ITER=20 node benchmarks/baseline/run-baseline.mjs
```

## Результаты (reference hardware: sandbox Linux 6.1, 2 vCPU, 3.9 GiB RAM, Node v22)

Прогон `2026-12-14` (полный JSON: `results/2026-12-14.json`).

| Метрика | p50 | p95 | Примечание |
|---|---|---|---|
| Cold start → local ready | 320 мс | — | spawn → первый 200 на `/` |
| `GET /` (index.html) | 1.85 мс | 3.98 мс | статическая раздача Express |
| `GET /spa/route` (SPA fallback) | 1.46 мс | 2.31 мс | wildcard route |
| Server RSS | ~73 МБ | — | процесс node+express |
| `/api/search` (no-net) | 14.8 мс | 52.9 мс | возврат `{results:[],error:true}` (upstream недоступен) |
| `/api/suggest` (no-net) | ~14 мс | ~27 мс | Google/DuckDuckGo fallback failure-path |
| `/api/weather` (no-net) | ~0.14 мс | ~0.19 мс | fail-fast, возврат `null` |
| `/proxy?url=…` (no-net) | ~0.15 мс | ~0.2 мс | возврат страницы ошибки |

### Интерпретация
- Локальная раздача и старт — быстрые (суб-миллисекундные p50).
- **Все внешние функции (поиск/подсказки/погода/прокси) зависят от третьих
  сервисов и при их недоступности тихо возвращают пустоту** — это зафиксировано
  как baseline поведения. В sandbox нет маршрута к DuckDuckGo/Google/open-meteo,
  поэтому реальная сетевая латентность этих функций здесь не измеряется; измерение
  переносится на среду с доступом к сети (ТЗ §6.1: сравнивать на одинаковом
  сетевом профиле).
- Нет явных таймаутов на `fetch` в `server.js` → при slow upstream ответ может
  зависать (риск A5 в threat-model).

## Что ещё предстоит измерить (после порта, Этап 6)
ТЗ §6.1 сценарии 1–11 (старт оболочки, отклик UI при 1/10/30 вкладках, поиск/
подсказки, 10k bookmarks/history, загрузка 100 МБ + pause/resume, сессия 30 мин,
закрытие/восстановление 20 вкладок, idle CPU/GPU/RAM). Эти сценарии требуют
реального движка (CEF) и Windows-среды — вне sandbox Этапа 0.
