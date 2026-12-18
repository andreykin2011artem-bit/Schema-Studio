<h1 align="center">Schema Studio</h1>

<p align="center">
  <b>От диаграммы базы данных до работающих моделей</b><br>
  Изучайте связи, проектируйте таблицы и генерируйте код в одном окне.
</p>

<p align="center">
  <a href="https://github.com/andreykin2011artem-bit/Schema-Studio/releases/download/v3.1.0/Schema-Studio-3.1.0-windows-x64.zip"><img src="docs/windows.svg" width="218" alt="Скачать Windows x64 ZIP"></a>
  &nbsp;
  <a href="https://github.com/andreykin2011artem-bit/Schema-Studio/releases/download/v3.1.0/Schema-Studio-3.1.0-linux-x64.tar.gz"><img src="docs/linux.svg" width="218" alt="Скачать Linux x86-64 TAR.GZ"></a>
</p>

<p align="center">
  <a href="https://github.com/andreykin2011artem-bit/Schema-Studio/releases/tag/v3.1.0">Релиз 3.1.0</a> ·
  <a href="docs/guide.md#первые-шаги">Установка</a> ·
  <a href="docs/schema-studio.mp4">▶ Обзор за 56 секунд</a> ·
  <a href="docs/plugins.md">API плагинов</a>
</p>

[![Как связаны товары и заказы в магазине](docs/diagram.gif)](docs/diagram.mp4)

**[▶ Диаграмма за 12 секунд](docs/diagram.mp4)** · Откройте демосхему, выберите `shop.products` и включите **Только связанные таблицы**. Сразу видно, где хранятся остатки и через какую таблицу товар попадает в заказ.

| Создание базы PostgreSQL | Генерация кода |
| :--- | :--- |
| [![Создание базы магазина по диаграмме](docs/postgres.gif)](docs/postgres.mp4) | [![Экспорт моделей из схемы](docs/codegen.gif)](docs/codegen.mp4) |
| **[▶ Создать базу · 12 с](docs/postgres.mp4)**<br>Нарисуйте схему магазина. По ней Schema Studio создаст в PostgreSQL новую базу с таблицами товаров, покупателей и заказов. Писать SQL вручную не придётся. | **[▶ Получить модели · 12 с](docs/codegen.mp4)**<br>Экспортируйте Django и SQLAlchemy или подключите плагин Sequelize. |

## Попробуйте на своей схеме

- **Открыть базу** — PostgreSQL и SQLite встроены. Для [MySQL](plugins/mysql) и [MongoDB](plugins/mongodb) есть плагины.
- **Поделиться** — передайте диаграмму с комментариями в [файле проекта](examples/shop.pgmap). Пароли и строки таблиц в него не попадают.
- **Начать с SQL** — выберите **Файл → Импорт .pgmap или .sql…** и откройте [пример магазина](examples/shop.sql).

[Руководство](docs/guide.md) · [Свой плагин](docs/plugins.md) · [Сборка из исходников](docs/guide.md#сборка-из-исходников) · [Участие в проекте](CONTRIBUTING.md) · [Apache 2.0](LICENSE)
