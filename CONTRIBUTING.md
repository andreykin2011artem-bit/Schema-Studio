# Участие в разработке

Для нового генератора или драйвера начните с [API плагинов](docs/plugins.md). Если текущего протокола достаточно, плагин можно выпускать в собственном репозитории. При изменении формата сохраняйте совместимость с проектами `.pgmap` и существующими профилями.

## Локальная проверка

Используйте Windows x64 или Linux x86-64, Rust 1.95.0 и Node.js 24 для примеров. Базовые проверки не подключаются к серверу.

```powershell
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
cargo test --release --locked plugins::tests::node_plugins -- --ignored
```

Для сборки отдельного файла Windows x64 запустите `.\scripts\package.ps1`, а в Linux x86-64 — `bash scripts/package-linux.sh`. Готовые файлы появляются в `dist`. GitHub Actions собирает бинарники без автоматической публикации. При подготовке GitHub Release прикладывайте сами файлы из `dist`, а не ZIP-контейнеры артефактов Actions.

## Интегционные тесты

Не направляйте тесты на рабочую БД. Каждый сценарий использует одноразовые серверы на 127.0.0.1.

- Для `db::postgres_fixture` и `app::submit_form` создайте отдельный PostgreSQL на порту 56349, в служебной БД postgres выполните [fixture.sql](fixture.sql). Тесты предполагают локальный вход пользователя postgres без пароля в изолированной среде.
- `tests::create_and_export` создаёт новую базу с именем из `PGMAP_TEST_DATABASE`, начинающимся с `pgmap_test_`. По умолчанию нужен PostgreSQL 17 на том же порту. Опционально задайте `PGMAP_TEST_DUMP` с путём к pg_dump. Для проверки серверного UUIDv7 используйте `PGMAP_TEST_MODE=server`, PostgreSQL 18 на порту 56350 и `PGMAP_TEST_PASSWORD`.
- Для `plugins::tests::adapters` установите зависимости через `npm ci --prefix plugins --ignore-scripts`. Требуются тестовые MySQL и MongoDB на портах 56351 и 56352, БД studio_demo и переменные `STUDIO_TEST_USER`, `STUDIO_TEST_PASSWORD`. Ожидаемая структура описана в [тесте](src/plugins/tests.rs).

В pull request опишите, что изменилось, приведите команды тестирования и укажите пропущенные проверки. Примеры должны использовать только вымышленные данные. Не прикладывайте реальные профили, пароли, ключи, локальные БД и дампы клиентов.
