<?php
// Stackyard's PHP upgrade check. Run by the PHP version a site would move
// to: parses every .php file with that version's own parser and looks for
// calls to functions it no longer has or warns about. Reads a JSON job
// from the file named first; prints a JSON report.
error_reporting(0);
ini_set('memory_limit', '1024M');
set_time_limit(0);

$job = json_decode(file_get_contents($argv[1]), true);
$deprecated = $job['deprecated'];
$removed = $job['removed'];
$limit = $job['limit'];
$skip = array_flip($job['skip']);

$issues = [];
$files = 0;
$more = false;

foreach ($job['parts'] as $part) {
    $root = $part['path'];
    $declared = [];
    $calls = [];
    if (!is_dir($root) && !is_file($root)) continue;
    $list = is_file($root) ? [new SplFileInfo($root)] : new RecursiveIteratorIterator(
        new RecursiveCallbackFilterIterator(
            new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS),
            function ($f) use ($skip) { return !($f->isDir() && isset($skip[strtolower($f->getFilename())])); }
        )
    );
    foreach ($list as $file) {
        if (!$file->isFile() || strtolower($file->getExtension()) !== 'php') continue;
        if ($file->getSize() > 2000000) continue;
        if ($files >= $limit) { $more = true; break 2; }
        $files++;
        $path = $file->getPathname();
        $rel = ltrim(substr($path, strlen($root)), '/\\');
        if ($rel === '') $rel = $file->getFilename();
        $code = @file_get_contents($path);
        if ($code === false) continue;
        try {
            $tokens = token_get_all($code, TOKEN_PARSE);
        } catch (Throwable $e) {
            $issues[] = ['part' => $part['name'], 'file' => $rel, 'line' => $e->getLine(),
                'level' => 'breaks', 'what' => 'syntax', 'detail' => $e->getMessage()];
            continue;
        }
        $n = count($tokens);
        $prev = null;
        for ($i = 0; $i < $n; $i++) {
            $t = $tokens[$i];
            if (!is_array($t)) { $prev = $t; continue; }
            if ($t[0] === T_WHITESPACE || $t[0] === T_COMMENT || $t[0] === T_DOC_COMMENT) continue;
            if (defined('T_DOLLAR_OPEN_CURLY_BRACES') && $t[0] === T_DOLLAR_OPEN_CURLY_BRACES && $job['interpolation']) {
                $issues[] = ['part' => $part['name'], 'file' => $rel, 'line' => $t[2],
                    'level' => 'warns', 'what' => 'interpolation', 'detail' => '"${var}" in strings'];
            }
            if ($t[0] === T_STRING || (defined('T_NAME_FULLY_QUALIFIED') && $t[0] === T_NAME_FULLY_QUALIFIED)) {
                $name = strtolower(ltrim($t[1], '\\'));
                $isDecl = is_array($prev) && $prev[0] === T_FUNCTION;
                if ($isDecl) { $declared[$name] = true; $prev = $t; continue; }
                $j = $i + 1;
                while ($j < $n && is_array($tokens[$j]) && ($tokens[$j][0] === T_WHITESPACE || $tokens[$j][0] === T_COMMENT)) $j++;
                $call = $j < $n && $tokens[$j] === '(';
                $member = is_array($prev) && in_array($prev[0], [T_OBJECT_OPERATOR, T_DOUBLE_COLON, T_NEW, defined('T_NULLSAFE_OBJECT_OPERATOR') ? T_NULLSAFE_OBJECT_OPERATOR : -1], true);
                if ($call && !$member) {
                    if (isset($removed[$name]) || isset($deprecated[$name]) || strncmp($name, 'mysql_', 6) === 0 || strncmp($name, 'mcrypt_', 7) === 0) {
                        $calls[] = [$name, $rel, $t[2]];
                    }
                }
            }
            $prev = $t;
        }
    }
    foreach ($calls as [$name, $rel, $line]) {
        if (isset($declared[$name])) continue; // the code brings its own
        if (!function_exists($name)) {
            $issues[] = ['part' => $part['name'], 'file' => $rel, 'line' => $line,
                'level' => 'breaks', 'what' => $name, 'detail' => $removed[$name] ?? 'not in this PHP'];
        } elseif (isset($deprecated[$name])) {
            $issues[] = ['part' => $part['name'], 'file' => $rel, 'line' => $line,
                'level' => 'warns', 'what' => $name, 'detail' => $deprecated[$name]];
        }
    }
}

echo json_encode(['php' => PHP_VERSION, 'files' => $files, 'more' => $more, 'issues' => $issues]);
