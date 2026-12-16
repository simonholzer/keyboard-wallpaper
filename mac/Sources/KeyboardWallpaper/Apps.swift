// Installed apps and name matching for autocomplete.
//
// Matching ignores case, spaces and punctuation, so "visual st" finds
// "Visual Studio Code". Every word boundary of an app name can be a starting
// point, so "chr" also finds "Google Chrome". A suggestion stays while the
// user keeps typing; the session only ends after a real idle pause.

import Foundation

let typingIdleSeconds = 5.0

/// Lower-case letters and digits only; spaces and punctuation are dropped.
func normalizeAppText(_ s: String) -> String {
    var out = ""
    for scalar in s.lowercased().unicodeScalars where CharacterSet.alphanumerics.contains(scalar) {
        out.unicodeScalars.append(scalar)
    }
    return out
}

/// Alphanumeric words of `s`, lower-cased and stripped of punctuation.
func normalizedWords(_ s: String) -> [String] {
    s.split(whereSeparator: { ch in
        ch.unicodeScalars.contains { !CharacterSet.alphanumerics.contains($0) }
    }).map { normalizeAppText(String($0)) }.filter { !$0.isEmpty }
}

/// All prefixes that can complete this candidate: the full name, the name
/// from each later word boundary, and a manual keyword's typed word.
private func candidateKeys(_ k: Keyword) -> [(String, Int)] {
    let parts = normalizedWords(k.label)
    var keys: [(String, Int)] = []
    for i in parts.indices { keys.append((parts[i...].joined(), i)) }
    let keyword = normalizeAppText(String(k.word))
    if !keyword.isEmpty { keys.append((keyword, 0)) }
    return keys
}

/// 0 = full name equal, 1 = full name starts with text, 2 = later word equal,
/// 3 = later word starts with text. Lower is better; nil means no match.
private func matchRank(typed: [String], keys: [(String, Int)]) -> Int? {
    var best: Int?
    for start in typed.indices {
        let phrase = typed[start...].joined()
        if phrase.isEmpty { continue }
        for (key, at) in keys where key.hasPrefix(phrase) {
            let r: Int
            if at == 0 {
                r = key == phrase ? 0 : 1
            } else {
                r = key == phrase ? 2 : 3
            }
            best = min(best ?? r, r)
        }
    }
    return best
}

/// The single best matching app or keyword for the typed text.
func topSuggestion(typed: String, keywords: [Keyword], apps: [Keyword]) -> Keyword? {
    let typedWords = normalizedWords(typed)
    if typedWords.isEmpty { return nil }

    var seen = Set<String>()
    var best: (Int, Int, String, Keyword)?
    for k in keywords + apps {
        if k.open.trimmingCharacters(in: .whitespaces).isEmpty ||
            k.label.trimmingCharacters(in: .whitespaces).isEmpty { continue }
        let id = k.label.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !seen.insert(id).inserted { continue }
        guard let r = matchRank(typed: typedWords, keys: candidateKeys(k)) else { continue }
        let item = (r, k.label.count, k.label.lowercased(), k)
        if let b = best {
            if item.0 < b.0 || (item.0 == b.0 && (item.1 < b.1 || (item.1 == b.1 && item.2 < b.2))) {
                best = item
            }
        } else {
            best = item
        }
    }
    return best?.3
}

/// Lists the apps in the usual Applications folders. Called again every few
/// seconds, so an app installed while the wallpaper runs is picked up without
/// a restart.
enum AppCatalog {
    static func installed() -> [Keyword] {
        let fm = FileManager.default
        let home = fm.homeDirectoryForCurrentUser.path
        var dirs = ["/Applications", "/System/Applications", home + "/Applications"]
        dirs += dirs.map { $0 + "/Utilities" }

        var out: [Keyword] = []
        for dir in dirs {
            guard let items = try? fm.contentsOfDirectory(atPath: dir) else { continue }
            for item in items where item.hasSuffix(".app") && !item.hasPrefix(".") {
                let path = (dir as NSString).appendingPathComponent(item)
                var isDir: ObjCBool = false
                guard fm.fileExists(atPath: path, isDirectory: &isDir), isDir.boolValue else { continue }
                let name = String(item.dropLast(4))
                let word = normalizeAppText(name)
                if word.isEmpty { continue }
                out.append(Keyword(word: Array(word), label: name, open: path))
            }
        }
        return out.sorted { $0.label.localizedCaseInsensitiveCompare($1.label) == .orderedAscending }
    }
}
