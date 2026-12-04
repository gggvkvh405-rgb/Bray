const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const yauzl = require('yauzl');
const { pipeline } = require('node:stream/promises');

const EXTENSION_ID = /^[a-p]{32}$/;
const MAX_CRX_BYTES = 100 * 1024 * 1024;
const MAX_UNPACKED_BYTES = 250 * 1024 * 1024;
const CRX3_CONTEXT = Buffer.from('CRX3 SignedData\0', 'ascii');

function readVarint(buffer, cursor) {
  let value = 0n;
  let shift = 0n;
  while (cursor.offset < buffer.length && shift < 70n) {
    const byte = buffer[cursor.offset++];
    value |= BigInt(byte & 0x7f) << shift;
    if (!(byte & 0x80)) return Number(value);
    shift += 7n;
  }
  throw new Error('Повреждён заголовок расширения.');
}

function protobufFields(buffer) {
  const fields = [];
  const cursor = { offset: 0 };
  while (cursor.offset < buffer.length) {
    const tag = readVarint(buffer, cursor);
    const number = tag >>> 3;
    const wire = tag & 7;
    if (!number) throw new Error('Повреждён заголовок расширения.');
    if (wire === 2) {
      const size = readVarint(buffer, cursor);
      if (size < 0 || size > buffer.length - cursor.offset) throw new Error('Повреждён заголовок расширения.');
      fields.push({ number, wire, value: buffer.subarray(cursor.offset, cursor.offset + size) });
      cursor.offset += size;
    } else if (wire === 0) {
      readVarint(buffer, cursor);
    } else if (wire === 1) {
      cursor.offset += 8;
    } else if (wire === 5) {
      cursor.offset += 4;
    } else {
      throw new Error('Неподдерживаемый формат расширения.');
    }
    if (cursor.offset > buffer.length) throw new Error('Повреждённый заголовок расширения.');
  }
  return fields;
}

function extensionIdFromKey(key) {
  const digest = crypto.createHash('sha256').update(key).digest();
  return [...digest.subarray(0, 16)].map(byte => `${String.fromCharCode(97 + (byte >> 4))}${String.fromCharCode(97 + (byte & 15))}`).join('');
}

async function readBoundedResponse(response) {
  if (!response.body) throw new Error('Пустой ответ Chrome Web Store.');
  const reader = response.body.getReader();
  const chunks = [];
  let total = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > MAX_CRX_BYTES) { await reader.cancel(); throw new Error('Размер расширения превышает 100 МБ.'); }
    chunks.push(Buffer.from(value));
  }
  return Buffer.concat(chunks, total);
}

function verifyCrx3(buffer, expectedId) {
  if (!Buffer.isBuffer(buffer) || buffer.length < 16 || buffer.length > MAX_CRX_BYTES || buffer.toString('ascii', 0, 4) !== 'Cr24') {
    throw new Error('Сервер вернул некорректный CRX-файл.');
  }
  const version = buffer.readUInt32LE(4);
  if (version !== 3) throw new Error('Поддерживаются только подписанные расширения CRX3 из Chrome Web Store.');
  const headerSize = buffer.readUInt32LE(8);
  const zipOffset = 12 + headerSize;
  if (!headerSize || zipOffset >= buffer.length || headerSize > 16 * 1024 * 1024) throw new Error('Повреждённый заголовок CRX.');

  const header = protobufFields(buffer.subarray(12, zipOffset));
  const signedHeader = header.find(field => field.number === 1 && field.wire === 2)?.value;
  if (!signedHeader) throw new Error('В CRX отсутствует подписанный заголовок.');
  const signedData = protobufFields(signedHeader);
  const crxId = signedData.find(field => field.number === 1 && field.wire === 2)?.value;
  const expectedBytes = Buffer.from(expectedId.replace(/[a-p]/g, char => (char.charCodeAt(0) - 97).toString(16)), 'hex');
  if (!crxId || crxId.length !== 16 || !crxId.equals(expectedBytes)) throw new Error('ID в подписи расширения не совпадает с выбранным расширением.');

  const signedMessage = Buffer.alloc(CRX3_CONTEXT.length + 4 + signedHeader.length);
  CRX3_CONTEXT.copy(signedMessage, 0);
  signedMessage.writeUInt32LE(signedHeader.length, CRX3_CONTEXT.length);
  signedHeader.copy(signedMessage, CRX3_CONTEXT.length + 4);
  let validProof = false;
  for (const field of header.filter(item => item.wire === 2 && (item.number === 2 || item.number === 3))) {
    try {
      const proof = protobufFields(field.value);
      const publicKey = proof.find(item => item.number === 1 && item.wire === 2)?.value;
      const signature = proof.find(item => item.number === 2 && item.wire === 2)?.value;
      if (!publicKey || !signature || extensionIdFromKey(publicKey) !== expectedId) continue;
      const key = crypto.createPublicKey({ key: publicKey, format: 'der', type: 'spki' });
      if (crypto.verify('sha256', signedMessage, key, signature)) { validProof = true; break; }
    } catch {}
  }
  if (!validProof) throw new Error('Не удалось проверить подпись расширения. Файл мог быть изменён.');
  return buffer.subarray(zipOffset);
}

function extensionStoreId(input) {
  const value = String(input || '').trim();
  if (EXTENSION_ID.test(value)) return value;
  try {
    const url = new URL(value);
    if (!['chromewebstore.google.com', 'chrome.google.com'].includes(url.hostname)) return '';
    const segments = url.pathname.split('/').filter(Boolean);
    return segments.find(segment => EXTENSION_ID.test(segment)) || '';
  } catch { return ''; }
}

function safeExtensionInfo(manifest, id, installPath) {
  return {
    id,
    name: String(manifest.name || 'Расширение').replace(/__MSG_[\w@]+__/g, 'Расширение').slice(0, 100),
    version: String(manifest.version || '').slice(0, 32),
    description: String(manifest.description || '').replace(/__MSG_[\w@]+__/g, '').slice(0, 240),
    path: installPath
  };
}

async function extractZipSafely(zipPath, destination) {
  fs.mkdirSync(destination, { recursive: true });
  return new Promise((resolve, reject) => {
    let archive;
    let done = false;
    let entries = 0;
    let totalBytes = 0;
    const fail = error => {
      if (done) return;
      done = true;
      try { archive?.close(); } catch {}
      reject(error);
    };
    yauzl.open(zipPath, { lazyEntries: true, autoClose: true, decodeStrings: true, strictFileNames: true, validateEntrySizes: true }, (openError, zipFile) => {
      if (openError) return fail(openError);
      archive = zipFile;
      archive.on('error', fail);
      archive.on('end', () => { if (!done) { done = true; resolve(); } });
      archive.on('entry', entry => {
        (async () => {
          if (++entries > 20000) throw new Error('В пакете слишком много файлов.');
          const name = entry.fileName;
          if (!name || name.includes('\\') || name.includes('\0') || name.startsWith('/') || /^[a-zA-Z]:/.test(name)) throw new Error('В архиве обнаружен небезопасный путь.');
          const segments = name.split('/').filter(Boolean);
          if (!segments.length || segments.some(segment => segment === '.' || segment === '..')) throw new Error('В архиве обнаружен небезопасный путь.');
          const outputPath = path.resolve(destination, ...segments);
          if (!outputPath.startsWith(`${path.resolve(destination)}${path.sep}`)) throw new Error('В архиве обнаружен выход за пределы папки.');
          const unixMode = (entry.externalFileAttributes >>> 16) & 0xffff;
          const fileType = unixMode & 0xf000;
          if (fileType && ![0x8000, 0x4000].includes(fileType)) throw new Error('В архиве есть ссылка или специальный файл.');
          const isDirectory = name.endsWith('/') || fileType === 0x4000;
          if (!Number.isSafeInteger(entry.uncompressedSize) || entry.uncompressedSize < 0 || entry.uncompressedSize > MAX_CRX_BYTES) throw new Error('Файл внутри расширения слишком большой.');
          totalBytes += entry.uncompressedSize;
          if (totalBytes > MAX_UNPACKED_BYTES) throw new Error('Распакованный пакет расширения слишком большой.');
          if (isDirectory) fs.mkdirSync(outputPath, { recursive: true });
          else {
            fs.mkdirSync(path.dirname(outputPath), { recursive: true });
            const input = await new Promise((res, rej) => archive.openReadStream(entry, (error, stream) => error ? rej(error) : res(stream)));
            await pipeline(input, fs.createWriteStream(outputPath, { flags: 'wx' }));
          }
          archive.readEntry();
        })().catch(fail);
      });
      archive.readEntry();
    });
  });
}

function readManifest(directory) {
  let manifestPath = path.join(directory, 'manifest.json');
  if (!fs.existsSync(manifestPath)) {
    const children = fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory());
    if (children.length === 1) manifestPath = path.join(directory, children[0].name, 'manifest.json');
  }
  if (!fs.existsSync(manifestPath)) throw new Error('В пакете нет manifest.json в корне.');
  const base = path.dirname(manifestPath);
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  if (!manifest || Number(manifest.manifest_version) !== 3 || !manifest.name || !manifest.version) {
    throw new Error('Ожидается расширение Manifest V3 с корректным manifest.json.');
  }
  return { manifest, directory: base };
}

function createExtensionManager({ app, session, net, dialog, getWindow }) {
  const extensionRoot = path.join(app.getPath('userData'), 'extensions');
  const indexFile = path.join(extensionRoot, 'installed.json');
  const entries = new Map();
  let installing = false;

  const save = () => {
    fs.mkdirSync(extensionRoot, { recursive: true });
    const tempFile = `${indexFile}.tmp`;
    fs.writeFileSync(tempFile, JSON.stringify([...entries.values()].map(({ id, name, version, description, path: installPath }) => ({ id, name, version, description, path: installPath })), null, 2));
    fs.renameSync(tempFile, indexFile);
  };
  const getInstalled = () => [...entries.values()].map(({ id, name, version, description }) => ({ id, name, version, description }));

  async function loadStoredExtensions() {
    const siteSession = session.fromPartition('persist:byazen-sites');
    let saved = [];
    try { saved = JSON.parse(fs.readFileSync(indexFile, 'utf8')); } catch {}
    for (const item of saved) {
      if (!item || !EXTENSION_ID.test(item.id) || typeof item.path !== 'string' || !fs.existsSync(path.join(item.path, 'manifest.json'))) continue;
      try {
        const loaded = await siteSession.extensions.loadExtension(item.path, { allowFileAccess: false });
        if (loaded.id !== item.id) { siteSession.extensions.removeExtension(loaded.id); continue; }
        const { manifest } = readManifest(item.path);
        entries.set(item.id, safeExtensionInfo(manifest, item.id, item.path));
      } catch (error) { console.warn('ByAzen: не удалось загрузить расширение', item.id, error.message); }
    }
    save();
  }

  async function installFromStore(input) {
    if (installing) throw new Error('Дождитесь завершения текущей установки.');
    const id = extensionStoreId(input);
    if (!id) throw new Error('Вставьте ссылку из Chrome Web Store или 32-символьный ID расширения.');
    installing = true;
    const staging = fs.mkdtempSync(path.join(os.tmpdir(), 'byazen-extension-'));
    let candidateInstallPath = '';
    try {
      const url = new URL('https://clients2.google.com/service/update2/crx');
      url.searchParams.set('response', 'redirect');
      url.searchParams.set('prodversion', process.versions.chrome || '120.0.0.0');
      url.searchParams.set('acceptformat', 'crx3');
      url.searchParams.set('x', `id=${id}&installsource=ondemand&uc`);
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), 45000);
      let crx;
      try {
        const response = await net.fetch(url, { redirect: 'follow', signal: controller.signal, credentials: 'omit' });
        if (!response.ok) throw new Error(`Chrome Web Store вернул ошибку загрузки (${response.status}).`);
        const finalHost = new URL(response.url || url.href).hostname;
        if (finalHost !== 'clients2.google.com' && !finalHost.endsWith('.googleusercontent.com')) throw new Error('Неожиданный адрес загрузки Chrome Web Store.');
        const contentLength = Number(response.headers.get('content-length') || 0);
        if (contentLength > MAX_CRX_BYTES) throw new Error('Размер расширения превышает 100 МБ.');
        crx = await readBoundedResponse(response);
      } finally { clearTimeout(timer); }
      const zip = verifyCrx3(crx, id);
      const zipPath = path.join(staging, 'package.zip');
      const unpackedPath = path.join(staging, 'unpacked');
      fs.writeFileSync(zipPath, zip, { flag: 'wx' });
      await extractZipSafely(zipPath, unpackedPath);
      const { manifest, directory } = readManifest(unpackedPath);
      const permissions = [...new Set([...(manifest.permissions || []), ...(manifest.host_permissions || []), ...(manifest.optional_permissions || []), ...(manifest.optional_host_permissions || [])])].slice(0, 16);
      const permissionText = permissions.length ? permissions.map(value => `• ${String(value).slice(0, 100)}`).join('\n') : 'Манифест не объявляет разрешения.';
      const owner = getWindow?.();
      const confirmationOptions = {
        type: 'warning', buttons: ['Установить', 'Отмена'], defaultId: 1, cancelId: 1, noLink: true,
        title: `Установить ${String(manifest.name).replace(/__MSG_[\w@]+__/g, 'расширение').slice(0, 80)}?`,
        message: 'Расширение получено из Chrome Web Store и имеет доступы, указанные разработчиком.',
        detail: `${permissionText}${permissions.length > 16 ? '\n• … и другие разрешения' : ''}\n\nРасширения могут читать или изменять данные на разрешённых сайтах. Устанавливайте только то, чему доверяете. Приватные вкладки ByAzen не передаются расширениям.`
      };
      const confirmation = owner && !owner.isDestroyed() ? await dialog.showMessageBox(owner, confirmationOptions) : await dialog.showMessageBox(confirmationOptions);
      if (confirmation.response !== 0) throw new Error('Установка отменена.');

      const destination = path.join(extensionRoot, id);
      fs.mkdirSync(extensionRoot, { recursive: true });
      if (directory !== unpackedPath) {
        const normalized = path.resolve(directory);
        if (!normalized.startsWith(`${path.resolve(unpackedPath)}${path.sep}`)) throw new Error('Небезопасная структура пакета.');
      }
      const siteSession = session.fromPartition('persist:byazen-sites');
      const previous = entries.get(id);
      const candidatePath = path.join(extensionRoot, `.staging-${id}-${Date.now()}`);
      candidateInstallPath = candidatePath;
      const backup = `${destination}.old`;
      fs.rmSync(candidatePath, { recursive: true, force: true });
      fs.cpSync(directory, candidatePath, { recursive: true });
      if (previous) siteSession.extensions.removeExtension(id);
      let candidate;
      try { candidate = await siteSession.extensions.loadExtension(candidatePath, { allowFileAccess: false }); }
      catch (error) {
        if (previous) { try { await siteSession.extensions.loadExtension(previous.path, { allowFileAccess: false }); } catch {} }
        throw error;
      }
      siteSession.extensions.removeExtension(candidate.id);
      if (candidate.id !== id) {
        if (previous) { try { await siteSession.extensions.loadExtension(previous.path, { allowFileAccess: false }); } catch {} }
        throw new Error('ID установленного расширения не совпал с ID в Chrome Web Store.');
      }
      fs.rmSync(backup, { recursive: true, force: true });
      if (previous && fs.existsSync(destination)) fs.renameSync(destination, backup);
      else fs.rmSync(destination, { recursive: true, force: true });
      try {
        fs.renameSync(candidatePath, destination);
        const loaded = await siteSession.extensions.loadExtension(destination, { allowFileAccess: false });
        if (loaded.id !== id) throw new Error('Не удалось включить установленное расширение.');
      } catch (error) {
        siteSession.extensions.removeExtension(id);
        fs.rmSync(destination, { recursive: true, force: true });
        if (fs.existsSync(backup)) {
          fs.renameSync(backup, destination);
          try { await siteSession.extensions.loadExtension(destination, { allowFileAccess: false }); } catch {}
        }
        throw error;
      }
      fs.rmSync(backup, { recursive: true, force: true });
      const info = safeExtensionInfo(manifest, id, destination);
      entries.set(id, info);
      save();
      return { ...info, refreshed: true };
    } finally {
      installing = false;
      if (candidateInstallPath) fs.rmSync(candidateInstallPath, { recursive: true, force: true });
      fs.rmSync(staging, { recursive: true, force: true });
    }
  }

  function remove(idValue) {
    const id = String(idValue || '');
    if (!EXTENSION_ID.test(id) || !entries.has(id)) throw new Error('Расширение не найдено.');
    const siteSession = session.fromPartition('persist:byazen-sites');
    siteSession.extensions.removeExtension(id);
    const record = entries.get(id);
    entries.delete(id);
    save();
    fs.rmSync(record.path, { recursive: true, force: true });
    return true;
  }
  return { loadStoredExtensions, getInstalled, installFromStore, remove };
}

module.exports = { createExtensionManager, extensionStoreId, verifyCrx3, extractZipSafely };
