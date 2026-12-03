---
worth: maybe
where: crates/shellio-control/tests/instance.rs
added: 2026-12-02
---
# Тест оставленных сокетов иногда соединяется с «мёртвым» сокетом

`leftover_sockets_are_replaced_by_new_owner_only` (`crates/shellio-control/tests/instance.rs:426`) ждёт `ConnectionRefused` от `connect` к сокету, который `leave_socket` создал `StdListener::bind` и сразу закрыл. В `make check` задачи 45 плана `navigator-panel` `connect` вернул `Ok` (`target/runs/20261128-navigator-panel/task-45/check.log`); пять повторов двоичного файла подряд прошли.

Кандидат, не проверенный: на macOS сокет получает `FD_CLOEXEC` отдельным вызовом после `socket()`, а соседние тесты того же двоичного файла запускают `/bin/test` (`descriptors_are_not_inherited` и вспомогательная функция у `instance.rs:484`). Потомок, порождённый в этом окне, наследует слушающий дескриптор до `exec`, и сокет на это время принимает соединения.

Решить: проверить кандидата (например, повтором с `--test-threads=1` против параллельного) и сделать тест независимым от порождения потомков соседями — сериализовать тесты с `Command` или закрывать сокет до записи на диск иначе.
