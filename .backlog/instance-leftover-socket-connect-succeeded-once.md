---
worth: maybe
where: crates/shellio-control/tests/instance.rs
added: 2026-11-30
---
# `leftover_sockets_are_replaced_by_new_owner_only` однажды соединился с оставленным сокетом

В прогоне `cargo test --locked -p shellio-control -p shellioctl` 2026-11-30 сразу после сборки (`target/np-task3/gpop-test-2.log`) тест упал на `instance.rs:426`: `StdStream::connect(&published).unwrap_err()` получил `Ok(UnixStream { peer: "/tmp/shellio-rK7B7t/state/shellio.sock" })` вместо отказа `ConnectionRefused`.
Сокет оставляет `leave_socket` (`instance.rs:71`): `drop(StdListener::bind(path)?)`, слушатель к моменту соединения уже закрыт, каталог — собственный `tempdir` теста.
Повтор той же команды без правок кода прошёл (`target/np-task3/gpop-test-3.log`, 18 тестов файла). Остальные 17 тестов файла в упавшем прогоне прошли.

Причина не выяснялась: неизвестно, принял ли соединение ещё не закрытый слушатель или другой процесс на том же пути.
Нужно понять, гарантирует ли macOS отказ соединения сразу после `close` слушателя, и если нет — оставлять сокет способом, который не зависит от момента закрытия.
