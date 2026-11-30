---
worth: yes
where: plugins/navigator/src/model.rs
added: 2026-11-30
---
# `min_size` навигатора расходится с прототипом

Прототип объявляет навигатору `minSize: { w: 150, h: 60 }` (`prototype/js/plugins/navigator.js:190`). Манифест продукта берёт `MinSize::DEFAULT`, то есть 200×120 (`plugins/navigator/src/model.rs`, `crates/shellio-layout/src/model.rs`).

Из-за этого заглушка «Развернуть» в продукте появляется в теле от 150×60 до 200×120, где прототип ещё рисует дерево, обзор или крошки. В нижней зоне низкого окна это заметно сильнее всего.

Ни одно состояние реестра сверки сейчас не снимает навигатор в части такого размера, поэтому `make e2e` этого не видит. Правка — `min_size` манифеста по прототипу вместе с тестом `body_at_min_size_is_adapted_and_a_point_less_is_the_stub` и ожиданием `plugins.sh` (`navigator|Навигатор|left|per_workbench|200|120`).
