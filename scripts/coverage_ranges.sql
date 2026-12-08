-- Exact canonical intervals without generating every missing block height.
-- Parameters are validated integers supplied by archive_check.py / psql.
WITH selected AS (
    SELECT number FROM blocks
    WHERE instance_id = :instance_id AND canonical
      AND number BETWEEN :from_block AND :to_block
), distinct_numbers AS (
    SELECT DISTINCT number FROM selected
), islands AS (
    SELECT number, number - ROW_NUMBER() OVER (ORDER BY number) AS island
    FROM distinct_numbers
), boundaries AS (
    SELECT :from_block - 1 AS number
    UNION SELECT number FROM distinct_numbers
    UNION SELECT :to_block + 1 AS number
), neighbors AS (
    SELECT number, LEAD(number) OVER (ORDER BY number) AS next_number FROM boundaries
)
SELECT 'covered' AS kind, MIN(number) AS start_block, MAX(number) AS end_block,
       COUNT(*) AS block_count FROM islands GROUP BY island
UNION ALL
SELECT 'gap' AS kind, number + 1 AS start_block, next_number - 1 AS end_block,
       next_number - number - 1 AS block_count FROM neighbors WHERE next_number > number + 1
UNION ALL
SELECT 'duplicate' AS kind, number AS start_block, number AS end_block,
       COUNT(*) AS block_count FROM selected GROUP BY number HAVING COUNT(*) > 1
ORDER BY start_block, kind;
