// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The locale layer: English by default, the mockup's Russian texts in a
//! second table. Views never hardcode a string — they name a key.

use std::env::var;
/// The locale a view asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    /// The default: English copy.
    English,
    /// The mockup's Russian texts.
    Russian
}

/// The English table — the default every locale falls back to.
const EN: &[(&str, &str)] = &[
    ("app.name", "Xenon"),
    ("app.window_title", "Xenon — command center"),
    ("status.running", "Server running"),
    ("status.stopped", "Server stopped"),
    ("status.working", "Working…"),
    ("version.label", "SERVER"),
    ("version.current", "current"),
    ("version.update", "update available"),
    ("mem.weights", "Weights"),
    ("mem.kv", "KV"),
    ("mem.working", "Working"),
    ("mem.npu", "NPU ≈"),
    ("mem.system", "System"),
    ("mem.free", "Free"),
    ("kpi.decode", "DECODE"),
    ("kpi.prefill", "PREFILL"),
    ("kpi.inflight", "IN FLIGHT"),
    ("kpi.cache", "CACHE"),
    ("unit.tok_s", "tok/s"),
    ("unit.queue", "queue"),
    ("unit.gib", "GiB"),
    ("unit.pct", "%"),
    ("unit.mhz", "MHz"),
    ("unit.w", "W"),
    ("unit.c", "°C"),
    ("stat.clock", "CLOCK"),
    ("stat.power", "POWER"),
    ("stat.temp", "TEMP"),
    ("stat.models", "MODELS"),
    ("card.gpu", "iGPU"),
    ("card.npu", "NPU"),
    ("card.cpu", "CPU"),
    ("mem.title", "MEMORY"),
    ("spec.npu.note", "small models"),
    ("spec.cpu", "%model% · %cores% cores / %threads% threads"),
    (
        "mem.note.ok",
        "Headroom is fine: %gib% GiB free. Estimate, not a measurement."
    ),
    (
        "mem.warn.low",
        "Under 10 GiB free — stalls are possible. Shrink the KV pool or unload specialists."
    ),
    ("subtitle.product", "Halogen Flash Server"),
    ("action.restart", "Restart"),
    ("action.run", "Run"),
    ("action.stop", "Stop"),
    (
        "topbar.hidden.right",
        "Hidden: updates · endpoints · journal"
    ),
    ("topbar.forced.fit", "Fit to window"),
    ("value.missing", "—"),
    (
        "banner.stale",
        "Status unavailable — showing the last known state. Run `xenon doctor` to check the engine."
    ),
    ("models.header", "iGPU · MAIN MODEL"),
    ("models.sub", "chat · messages · responses · port %port%"),
    ("models.unified", "unified %gib% GiB · GTT"),
    ("tog.thinking", "Thinking"),
    ("tog.vision", "Vision"),
    ("tog.cache", "Cache"),
    ("model.speed.none", "no data"),
    ("model.preview", "preview"),
    ("spec.header", "NPU · SPECIALISTS · %n% OF %m% LOADED"),
    (
        "spec.note",
        "◆ — you install the weights · ASR and TTS run one at a time"
    ),
    ("preset.off", "All off"),
    ("preset.voice", "Voice"),
    ("preset.rag", "RAG"),
    ("preset.all", "All"),
    ("cat.decision", "Decision"),
    ("cat.embedding", "Embeddings"),
    ("cat.rerank", "Rerank"),
    ("cat.moderation", "Moderation"),
    ("cat.text", "Text"),
    ("cat.image", "Vision"),
    ("cat.speech", "Speech"),
    ("cat.ocr", "Documents"),
    ("upd.title", "UPDATES"),
    ("upd.pending", "pending: %n%"),
    ("upd.all", "all current"),
    ("upd.btn.update", "Update"),
    ("upd.btn.copied", "Copied"),
    ("upd.btn.current", "Current"),
    ("upd.btn.pinned", "Pinned"),
    ("upd.btn.own", "Manual"),
    ("upd.pinned", "pinned to %v%"),
    ("upd.own", "licenses belong to the weight authors"),
    (
        "upd.footnote",
        "Sources: CHANGELOG, Hugging Face. Statuses are examples."
    ),
    ("api.title", "API · ENDPOINTS"),
    ("api.rate", "REQ/MIN"),
    ("log.title", "JOURNAL"),
    ("log.copy", "COPY"),
    ("confirm.title", "PENDING CHANGES"),
    ("confirm.effect", "the server restarts to apply"),
    ("confirm.apply", "APPLY"),
    ("confirm.cancel", "CANCEL"),
    ("confirm.on", "on"),
    ("confirm.off", "off")
];

/// The Russian table — the mockup's texts.
const RU: &[(&str, &str)] = &[
    ("app.name", "Xenon"),
    ("app.window_title", "Xenon — командный центр"),
    ("status.running", "Сервер работает"),
    ("status.stopped", "Сервер остановлен"),
    ("status.working", "Работа…"),
    ("version.label", "СЕРВЕР"),
    ("version.current", "актуальная"),
    ("version.update", "есть"),
    ("mem.weights", "Веса"),
    ("mem.kv", "KV"),
    ("mem.working", "рабочая"),
    ("mem.npu", "NPU ≈"),
    ("mem.system", "система"),
    ("mem.free", "свободно"),
    ("kpi.decode", "ДЕКОД"),
    ("kpi.prefill", "ПРЕФИЛЛ"),
    ("kpi.inflight", "В РАБОТЕ"),
    ("kpi.cache", "КЭШ"),
    ("unit.tok_s", "ток/с"),
    ("unit.queue", "очередь"),
    ("unit.gib", "ГиБ"),
    ("unit.pct", "%"),
    ("unit.mhz", "МГц"),
    ("unit.w", "Вт"),
    ("unit.c", "°C"),
    ("stat.clock", "ЧАСТОТА"),
    ("stat.power", "МОЩН."),
    ("stat.temp", "ТЕМП."),
    ("stat.models", "МОДЕЛЕЙ"),
    ("card.gpu", "iGPU"),
    ("card.npu", "NPU"),
    ("card.cpu", "CPU"),
    ("mem.title", "ПАМЯТЬ"),
    ("spec.npu.note", "малые модели"),
    ("spec.cpu", "%model% · %cores% ядер / %threads% потока"),
    (
        "mem.note.ok",
        "Запас в норме: %gib% ГиБ свободно. Оценка, не замер."
    ),
    (
        "mem.warn.low",
        "Свободно меньше 10 ГиБ — возможны подвисания. Уменьшите KV-пул или выгрузите специалистов."
    ),
    ("subtitle.product", "Halogen Flash Server"),
    ("action.restart", "Перезапуск"),
    ("action.run", "Запустить"),
    ("action.stop", "Остановить"),
    (
        "topbar.hidden.right",
        "Скрыто: обновления · эндпоинты · журнал"
    ),
    ("topbar.forced.fit", "Подогнать под окно"),
    ("value.missing", "—"),
    (
        "banner.stale",
        "Статус недоступен — показаны последние известные данные. Проверьте окружение: `xenon doctor`."
    ),
    ("models.header", "iGPU · ГЛАВНАЯ МОДЕЛЬ"),
    ("models.sub", "chat · messages · responses · порт %port%"),
    ("models.unified", "объединённые %gib% ГиБ · GTT"),
    ("tog.thinking", "Thinking"),
    ("tog.vision", "Vision"),
    ("tog.cache", "Кэш"),
    ("model.speed.none", "нет данных"),
    ("model.preview", "preview"),
    ("spec.header", "NPU · СПЕЦИАЛИСТЫ · %n% ИЗ %m% ЗАГРУЖЕНО"),
    (
        "spec.note",
        "◆ — веса ставите вы · ASR и TTS работают по одному"
    ),
    ("preset.off", "Всё выкл"),
    ("preset.voice", "Голос"),
    ("preset.rag", "RAG"),
    ("preset.all", "Всё"),
    ("cat.decision", "Решения"),
    ("cat.embedding", "Эмбеддинги"),
    ("cat.rerank", "Реранк"),
    ("cat.moderation", "Модерация"),
    ("cat.text", "Текст"),
    ("cat.image", "Зрение · омни"),
    ("cat.speech", "Речь"),
    ("cat.ocr", "Документы · картинки"),
    ("upd.title", "ОБНОВЛЕНИЯ"),
    ("upd.pending", "ждут: %n%"),
    ("upd.all", "всё актуально"),
    ("upd.btn.update", "Обновить"),
    ("upd.btn.copied", "Скопировано"),
    ("upd.btn.current", "Актуально"),
    ("upd.btn.pinned", "Закреплён"),
    ("upd.btn.own", "Вручную"),
    ("upd.pinned", "закреплён на %v%"),
    ("upd.own", "лицензии у авторов весов"),
    (
        "upd.footnote",
        "Источники: CHANGELOG, Hugging Face. Статусы в макете — пример."
    ),
    ("api.title", "API · ЭНДПОИНТЫ"),
    ("api.rate", "ЗАПР/МИН"),
    ("log.title", "ЖУРНАЛ"),
    ("log.copy", "КОПИРОВАТЬ"),
    ("confirm.title", "ИЗМЕНЕНИЯ"),
    ("confirm.effect", "сервер перезапустится для применения"),
    ("confirm.apply", "ПРИМЕНИТЬ"),
    ("confirm.cancel", "ОТМЕНА"),
    ("confirm.on", "вкл"),
    ("confirm.off", "выкл")
];

/// The text a key names in one table, if the table carries it.
fn lookup(table: &'static [(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, text)| *text)
}

/// The locale the process runs in: Russian only when explicitly asked.
#[must_use]
pub fn locale() -> Locale {
    match var("XENON_CENTER_LOCALE").as_deref() {
        Ok("ru") => Locale::Russian,
        _ => Locale::English
    }
}

/// The text a key names in the process locale, English as the fallback.
#[must_use]
pub fn t(key: &str) -> String {
    t_in(key, locale())
}

/// The text a key names in one locale; unknown keys answer with the key.
pub fn t_in(key: &str, locale: Locale) -> String {
    let table = match locale {
        Locale::English => EN,
        Locale::Russian => RU
    };
    lookup(table, key)
        .or_else(|| lookup(EN, key))
        .map_or_else(|| key.to_string(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_exists_in_both_locales() {
        let english: std::collections::BTreeSet<_> = EN.iter().map(|(k, _)| *k).collect();
        let russian: std::collections::BTreeSet<_> = RU.iter().map(|(k, _)| *k).collect();
        assert_eq!(english, russian);
        assert!(!english.is_empty());
    }

    #[test]
    fn the_russian_table_carries_the_mockup_texts() {
        assert_eq!(t_in("action.restart", Locale::Russian), "Перезапуск");
        assert_eq!(t_in("status.running", Locale::Russian), "Сервер работает");
        assert_eq!(t_in("status.stopped", Locale::Russian), "Сервер остановлен");
        assert_eq!(t_in("kpi.decode", Locale::Russian), "ДЕКОД");
    }

    #[test]
    fn the_english_default_has_copy() {
        assert_eq!(t_in("action.restart", Locale::English), "Restart");
        assert_ne!(t_in("app.name", Locale::English), "");
    }

    #[test]
    fn an_unknown_key_falls_back_to_english_then_to_itself() {
        assert_eq!(t_in("no.such.key", Locale::Russian), "no.such.key");
    }

    #[test]
    fn t_answers_with_the_process_locale() {
        assert_ne!(t("app.name"), "");
    }
}
