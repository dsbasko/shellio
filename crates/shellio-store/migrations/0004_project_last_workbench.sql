-- Схема v4: последняя рабочая область проекта (ADR-0025, «Уточнено в P1.7 (планирование)»).
-- Ссылка мягкая, как `workspaces.last_workbench_id`: внешнего ключа нет, висячую ссылку
-- загрузка обнуляет с находкой. Поле заполняется из последней области воркспейса только у
-- проекта, которому она принадлежит: первое открытие проекта после обновления не уводит из
-- уже открытой области. У остальных проектов — `NULL`.

ALTER TABLE projects ADD COLUMN last_workbench_id BLOB;

UPDATE projects SET last_workbench_id = (
    SELECT workspaces.last_workbench_id
    FROM workspaces
    JOIN workbenches ON workbenches.id = workspaces.last_workbench_id
    WHERE workspaces.id = projects.workspace_id
      AND workbenches.project_id = projects.id
);
