# Архитектура — текущая и целевая (Этап 0)

## 1. Текущая архитектура (ByAzen 1.0.0)

```
┌──────────────────────────────────────────────────────────────┐
│ Electron main process (electron/main.js)                      │
│  • single-instance lock                                        │
│  • создаёт BrowserWindow (hidden titlebar на win32)            │
│  • стартует Express-сервер на 127.0.0.1:<port>               │
│  • setWindowOpenHandler → shell.openExternal (всё в системный) │
│  • will-navigate guard → внешние URL в системный браузер       │
└───────────────┬──────────────────────────────────────────────┘
                │ loadURL(http://127.0.0.1:<port>/)
                ▼
┌──────────────────────────────────────────────────────────────┐
│ Renderer (public/index.html, единый SPA, без фреймворков)     │
│  • Весь UI + логика браузера на «чистом» JS                   │
│  • Хранилище: localStorage (byazen:settings/bookmarks/history/ │
│    shortcuts)                                                  │
│  • Вкладки = <iframe>; сайты грузятся через /proxy?url= ИЛИ    │
│    напрямую (settings.proxy)                                   │
│  • preload (electron/preload.js) экспонирует window.           │
│    byazenDesktop = {electron:true, platform} ТОЛЬКО верхнему   │
│    фрейму                                                     │
└───────────────┬──────────────────────────────────────────────┘
                │ fetch
                ▼
┌──────────────────────────────────────────────────────────────┐
│ Express (server.js)                                           │
│  /api/suggest  → Google + DuckDuckGo fallback                 │
│  /api/weather  → open-meteo (хардкод Nizhnevartovsk)          │
│  /api/search   → DuckDuckGo HTML scrape + instant answer      │
│  /proxy?url=   → fetch внешнего сайта, снятие X-Frame-Options/ │
│                  CSP, инъект JS (перехват ссылок/форм,         │
│                  postMessage byazen-nav)                       │
│  /*            → статика public/ + SPA fallback               │
└──────────────────────────────────────────────────────────────┘
```

### Граф зависимостей
- `package.json`: `express` (runtime), `electron`+`electron-builder` (dev).
- Внешние сервисы при запуске: Google suggest, DuckDuckGo, open-meteo.
- Нет БД, нет миграций, нет сборки Rust/CEF.

### IPC-каналы (ТЗ §3.3 требует типизированный IPC)
- Единственный «IPC» — `contextBridge.exposeInMainWorld('byazenDesktop', …)`,
  отдающий только `{electron:true, platform}`. Реальных команд/событий нет.
- Сайт ↔ приложение общается через `postMessage` из инжектнутого прокси-скрипта
  (`parent.postMessage({type:'byazen-nav', …}, '*')`) — **без проверки origin**.
- `window.open`/navigation перехвачены в `main.js`.

### Потоки / процессы
- 1 Electron main + 1 renderer + (N) iframe-процессы браузера.
- Вся логика вкладок — в одном renderer-потоке; тяжёлые сайты в iframe могут
  подвесить UI (нет выделенного process-per-site isolation, т.к. iframe тот же
  renderer-origin через прокси).

## 2. Проблемы текущей архитектуры (почему нельзя просто «переписать JS на Rust»)

1. **Нет настоящего web-движка.** Вкладки — iframe+прокси. Сайты рендерятся не
   «в браузере», а через MITM-подобный прокси, что ломает множество сайтов
   (auth, CSP, subresource, postMessage-origin, Service Workers).
2. **Отсутствие изоляции сайтов.** Прокси отдаёт чужой HTML с origin приложения
   → проксированный сайт может читать `localStorage` приложения и DOM родителя.
3. **Открытый прокси / SSRF.** `/proxy?url=` принимает произвольный URL без
   фильтрации private/link-local/metadata — потенциальный SSRF.
4. **Нет типизированного IPC, разрешений, загрузок, приватных контекстов.**
5. **Нет локальной БД** — всё в localStorage (нет транзакций, миграций, размера).

Поэтому целевая архитектура — **Rust core + настоящий Chromium-движок (CEF)**,
сохраняя существующий HTML/CSS/JS UI как временный UI-слой (ТЗ §3.3), подключённый
к типизированным Rust-командам/событиям.

## 3. Целевая архитектура (каркас, ТЗ §3)

```
byazen/  (Cargo workspace, rust/)
├── crates/byazen-app         # composition root, startup/shutdown, graceful
├── crates/byazen-core        # доменные типы, use cases, ошибки, state machines
├── crates/byazen-browser     # адаптер CEF: BrowserEngine trait + CEF impl
├── crates/byazen-storage     # SQLite (rusqlite/sqlx), миграции, repositories
├── crates/byazen-network     # search/suggest/weather/update, HTTP policy
├── crates/byazen-downloads   # очередь загрузок, progress, resume, history
├── crates/byazen-extensions  # CWS, CRX3 verify, safe install/uninstall
├── crates/byazen-ai          # Ollama/LLM providers, typed tools
├── crates/byazen-speech      # Piper/Whisper/TTS bridge
├── crates/byazen-ipc         # разрешённые команды/события + sender validation
└── crates/byazen-ui-bridge   # связь Rust core ↔ HTML/JS UI (typed commands)
ui/                           # перенесённый public/index.html (+ адаптация под IPC)
migrations/                   # SQL schema versions
tests/                        # fixtures, integration/e2e/performance
docs/rust-port/
```

### Потоки (цель)
- Rust main thread: окна, IPC-диспетчер, команды UI. **Не выполняет** сетевые
  запросы/распаковку/хеширование — это в Tokio worker pool (`spawn_blocking`).
- CEF: отдельные процессы под рендеринг сайтов (site isolation из коробки).
- Типизированный IPC: `byazen-ui-bridge` версионирует схему команд/событий,
  валидирует `sender`, имеет `event_id` + монотонный `sequence` (обнаружение
  пропусков). Сайтам доступ к native-командам **запрещён**.

### Доменные сущности (ТЗ §3.1)
`BrowserWindowId`, `TabId`, `ProfileId`, `DownloadId`, `ExtensionId`,
`BookmarkId`, `CollectionId` — новые типы-обёртки (не голые строки/URL).
`Tab`, `Profile` (normal/ephemeral), `Download`, `Extension`, `Bookmark`,
`HistoryEntry`, `TabCollection`, `Reminder`, `ProjectSnapshot`, `AiConversation`,
`UserSettings` — с enum-состояниями и проверенными transition'ами.

## 4. Что сохраняется «как есть» на Этапе 0→1
- Внешний вид/бренд: тёмная палитра, вертикальные вкладки, SVG-иконки, сплэш.
- HTML/CSS/JS UI (`public/index.html`) временно оставляется, подключается к
  Rust-командам (ТЗ §3.3). Не удаляется до паритета.
- Логика поиска/подсказок/погоды переносится в `byazen-network` (Rust) с
  таймаутами и лимитами (сейчас их нет).
- Прокси `/proxy` переписывается в `byazen-proxy` (Rust) **только если** он
  остаётся в целевой поставке (ТЗ §2.8) — решается отдельно; с обязательной
  SSRF-защитой и проверкой DNS-rebinding.
