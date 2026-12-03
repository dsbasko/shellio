---
worth: yes
where: prototype/js/conformance.js
added: 2026-12-02
---
# Паспорт пишет радиус 0 у круга с `border-radius: 50%`

`conformance.js:481` берёт радиус из `cs.borderTopLeftRadius`; у `.radio` (`border-radius: 50%`, `prototype/css/app.css:274`) это проценты, и в паспорт попадает `radius: 0.0` (`passport.json` состояния). Продукт рисует круг 14 с радиусом 7.

Расхождение `sheet.body.content.opt.N.radio` `radius` 0 против 7 во всех ячейках `ws-move-block` (задача 41.2 плана `navigator-panel`, `target/e2e/conformance/20261202-165308-89967/`). Нужна мера: проценты переводятся в точки по кадру элемента; затем пересъём паспортов.
