// Reads AppKit captures and unmodified reference PNGs. Never changes the images.
import AppKit

struct Raster {
  let pixels: NSBitmapImageRep
  let offset: Int
  let offsetX: Int
  let scale: Int
  init(_ url: URL, _ title: Int, _ left: Int = 0, scale: Int = 1) throws {
    self.scale = scale
    pixels = NSBitmapImageRep(data: try Data(contentsOf: url))!
    offset = title
    offsetX = left
  }
  func rgb(_ x: Int, _ y: Int) -> Int {
    var samples = [Int](repeating: 0, count: 6)
    pixels.getPixel(&samples, atX: (x + offsetX) * scale, y: (y + offset) * scale)
    return samples[0] << 16 | samples[1] << 8 | samples[2]
  }
  func firstY(_ range: ClosedRange<Int>, _ x: Int, _ color: Int) -> Int? {
    range.first { rgb(x, $0) == color }
  }
  func firstX(_ range: ClosedRange<Int>, _ y: Int, _ color: Int) -> Int? {
    range.first { rgb($0, y) == color }
  }
  func inkBounds(_ x: ClosedRange<Int>, _ y: ClosedRange<Int>, threshold: Int = 195) -> [Int]? {
    var xs: [Int] = []
    var ys: [Int] = []
    for i in x {
      for j in y {
        let c = rgb(i, j)
        if c >> 16 < threshold && (c >> 8) & 255 < threshold + 3 {
          xs.append(i)
          ys.append(j)
        }
      }
    }
    guard let a = xs.min(), let b = xs.max(), let c = ys.min(), let d = ys.max() else { return nil }
    return [(a + b) / 2, (c + d) / 2]
  }
}

struct Measurement: Codable {
  var screen: String
  var anchor: String
  var original: Int?
  var actual: Int?
  var deviation: Int?
  var passed: Bool
}
let refs = URL(fileURLWithPath: CommandLine.arguments[1])
let shots = URL(fileURLWithPath: CommandLine.arguments[2])
let dest = URL(fileURLWithPath: CommandLine.arguments[3])
let signedApp = CommandLine.arguments.dropFirst(4).contains("--release")
var measures = [Measurement]()
let views = [
  ("历史", "locally-committed-changes-oss", "history/history"),
  ("文件状态", "stage-readme-and-show-diff-oss", "staged/staged"),
  ("未提交", "uncommitted-changes-oss", "uncommitted/work"),
  ("本地", "local-repos-screen", "browser/local"),
  ("克隆", "clone-repository-settings-successful-oss", "browser/clone"),
  ("推送", "push-settings-oss", "history/push"),
]
for (name, ref, shot) in views {
  if signedApp && !["历史", "文件状态", "未提交"].contains(name) { continue }
  // Push panel content begins after the dialog title at (232,161) in the Windows capture.
  let original = try Raster(
    refs.appendingPathComponent(ref + ".png"), name == "推送" ? 161 : 32, name == "推送" ? 232 : 0)
  let path = signedApp ? String(shot.split(separator: "/").last!) : "reference-" + shot
  let actual = try Raster(shots.appendingPathComponent(path + ".png"), 0)
  func anchor(_ title: String, _ f: (Raster) -> Int?) {
    let a = f(original)
    let b = f(actual)
    let delta: Int? = a.flatMap { x in b.map { abs($0 - x) } }
    measures.append(
      Measurement(
        screen: name, anchor: title, original: a, actual: b, deviation: delta,
        passed: (delta ?? 99) <= 2))
    if (delta ?? 99) > 2 { print("\(name) \(title): \(a ?? -1) -> \(b ?? -1)") }
  }
  if name == "推送" {
    for (item, region, ys) in [
      ("来源仓库", 116...165, 6...25), ("本地分支名", 71...174, 79...96), ("远程分支名", 401...496, 79...96),
      ("选中分支", 31...51, 79...98), ("跟踪分支", 743...765, 79...98), ("全选", 10...30, 205...225),
      ("推送标签", 4...25, 239...259),
    ] {
      anchor(item + " X") { $0.inkBounds(region, ys)?[0] }
      anchor(item + " Y") { $0.inkBounds(region, ys)?[1] }
    }
    anchor("分支列表上缘") { $0.firstY(47...59, 523, 0xffffff) }
    anchor("分支列表左缘") { $0.firstX(4...24, 56, 0xffffff) }
    anchor("分支列表右缘") { $0.firstX(760...792, 55, 0xf0f0f0) }
    anchor("分支列表下缘") { $0.firstY(88...115, 290, 0xf0f0f0) }
    anchor("远程地址上缘") { $0.firstY(0...12, 624, 0xcacaca) }
    anchor("远程地址左缘") { $0.firstX(195...203, 19, 0xcacaca) }
    anchor("分支框上缘") { $0.firstY(35...48, 353, 0xa0a0a0) }
    anchor("分支框下缘") { $0.firstY(220...237, 403, 0xa0a0a0) }
    anchor("分支框左缘") { $0.firstX(2...18, 140, 0xa0a0a0) }
    anchor("分支框右缘") { $0.firstX(780...799, 140, 0xa0a0a0) }
    // Measure the text independently of the Windows default-button focus ring.
    for (title, range) in [("推送", 651...709), ("取消", 724...787)] {
      anchor(title + " X") { $0.inkBounds(range, 241...258)?[0] }
      anchor(title + " Y") { $0.inkBounds(range, 241...258)?[1] }
    }
    continue
  }
  anchor("内容宽度") { $0.pixels.pixelsWide }
  anchor("内容高度") { $0.pixels.pixelsHigh - $0.offset }
  anchor("标签栏底边") { $0.firstY(12...36, 615, 0xf5f5f5) }
  anchor("工具栏底线") { $0.firstY(76...94, 658, 0xcccccc) }
  if name == "本地" || name == "克隆" {
    anchor("本地工具 X") { $0.inkBounds(12...52, 32...56)?[0] }
    anchor("克隆工具 X") { $0.inkBounds(220...268, 32...56)?[0] }
    for (label, x) in [("远程", 104), ("添加", 314), ("创建", 384)] {
      anchor(label + "工具 X") { $0.inkBounds((x - 15)...(x + 15), 33...57)?[0] }
      anchor(label + "工具 Y") { $0.inkBounds((x - 15)...(x + 15), 33...57)?[1] }
    }
    anchor("页面标题中线") { $0.inkBounds(38...400, 128...178)?[1] }
    if name == "克隆" {
      anchor("克隆按钮 X") { $0.firstX(40...90, 526, 0x0747a6) }
      anchor("克隆按钮 Y") { $0.firstY(504...530, 77, 0x0747a6) }
      for (title, y) in [("源地址", 219), ("目标路径", 283), ("书签名", 331)] {
        anchor(title + "上缘") { img in ((y - 6)...(y + 6)).first { img.rgb(220, $0) != 0xffffff } }
        anchor(title + "下缘") { img in ((y + 24)...(y + 35)).last { img.rgb(220, $0) != 0xffffff } }
        anchor(title + "左缘") { img in (48...64).first { img.rgb($0, y + 10) != 0xffffff } }
        anchor(title + "右缘") { img in (534...553).last { img.rgb($0, y + 10) != 0xffffff } }
      }
      for (title, y) in [("选择源", 219), ("选择目标", 283)] {
        anchor(title + "按钮上缘") { $0.firstY((y - 6)...(y + 6), 576, 0xe1e1e1) }
        anchor(title + "按钮左缘") { $0.firstX(554...566, y + 11, 0xe1e1e1) }
      }
      anchor("高级选项箭头 X") { $0.inkBounds(60...77, 461...485)?[0] }
      anchor("高级选项箭头 Y") { $0.inkBounds(60...77, 461...485)?[1] }
      anchor("本地分组中线") { $0.inkBounds(61...119, 410...425)?[1] }
      anchor("克隆按钮右缘") { $0.firstX(136...158, 532, 0xffffff) }
    } else {
      anchor("底部工具区") { $0.firstY(706...735, 682, 0xcccccc) }
      anchor("搜索框上缘") { img in (187...200).first { img.rgb(244, $0) != 0xffffff } }
      anchor("搜索框左缘") { img in (40...53).first { img.rgb($0, 212) != 0xffffff } }
      anchor("搜索框右缘") { img in (465...480).last { img.rgb($0, 212) != 0xffffff } }
      anchor("搜索框下缘") { img in (218...233).last { img.rgb(244, $0) != 0xffffff } }
      anchor("底栏分隔符") { $0.firstX(145...168, 742, 0xcccccc) }
      for (title, x) in [("新建分组", 60), ("查看远程", 181), ("在终端打开", 302)] {
        anchor(title + " X") { $0.inkBounds((x - 12)...(x + 12), 731...754)?[0] }
        anchor(title + " Y") { $0.inkBounds((x - 12)...(x + 12), 731...754)?[1] }
      }
    }
    continue
  }
  anchor("侧栏选中区左缘") { $0.firstX(1...35, name == "文件状态" ? 130 : 156, 0x3399ff) }
  anchor("侧栏选中区右缘") { $0.firstX(173...205, name == "文件状态" ? 130 : 156, 0xf5f5f5) }
  anchor("侧栏选中区上缘") { $0.firstY(103...170, 28, 0x3399ff) }
  for (item, x) in [
    ("提交", 28), ("拉取", 110), ("推送", 165), ("抓取", 220), ("分支", 300), ("合并", 355), ("贮藏", 435),
    ("丢弃", 514), ("标签", 569), ("工作流", 1003), ("远程", 1058), ("终端", 1112), ("文件夹", 1167),
    ("设置", 1223),
  ] {
    // Avoid badges sitting above and to the right of a toolbar symbol.
    let region = (x - 14)...(x + 13)
    anchor(item + "图标 X") { $0.inkBounds(region, 36...58)?[0] }
    anchor(item + "图标 Y") { $0.inkBounds(region, 36...58)?[1] }
  }
  if name != "文件状态" {
    anchor("记录区左缘") { $0.firstX(200...220, 137, 0x3399ff) }
    anchor("记录区上缘") { $0.firstY(115...150, 772, 0x3399ff) }
    anchor("表头日期边界") { $0.firstX(946...970, 115, 0xe5e5e5) }
    anchor("表头作者边界") { $0.firstX(1062...1086, 115, 0xe5e5e5) }
    anchor("表头提交边界") { $0.firstX(1171...1196, 115, 0xe5e5e5) }
    anchor("历史下方面板") { $0.firstY(464...489, 450, 0xf5f5f5) }
    anchor("首列图谱 X") { $0.inkBounds(216...238, 170...184)?[0] }
  }
  if name == "未提交" {
    anchor("待处理文件图标 X") { $0.firstX(214...239, 716, 0xffab00) }
    anchor("待处理文件图标 Y") { $0.firstY(703...722, 225, 0xffab00) }
    continue
  }
  anchor("文件图标 X") { $0.firstX(732...754, name == "文件状态" ? 127 : 490, 0xffab00) }
  let start = name == "文件状态" ? 142 : 505
  anchor("差异区上缘") { $0.firstY((start - 4)...(start + 3), 955, 0xffffff) }
  anchor("差异区行号列边界") { $0.firstX(788...813, start + 8, 0xcccccc) }
  anchor("删除行上缘") { $0.firstY((start + 45)...(start + 78), 1224, 0xfee8e9) }
  anchor("新增行上缘") { $0.firstY((start + 65)...(start + 112), 1224, 0xddffdd) }
  if name == "文件状态" {
    anchor("提交编辑区边界") { $0.firstY(697...728, 591, 0xcccccc) }
    anchor("提交说明左缘") { $0.firstX(240...268, 770, 0xffffff) }
    anchor("提交说明上缘") { $0.firstY(739...766, 712, 0xffffff) }
  }
}
// The annotated Atlassian KB captures are 2x. Sample original pixels in
// logical coordinates. Dynamic commit IDs, branch names and notes are excluded.
for (name, ref, shot, x, y, w, h) in [
  ("创建分支", "create-branch", "batch/create", 359, 164, 600, 225),
  ("删除分支", "DeleteBranchST1", "batch/delete", 361, 167, 600, 299),
  ("Git Flow", "git-flow", "flow/initialise", 504, 154, 379, 257),
  ("合并", "merge", "merge-picker/merge", 257, 159, 874, 536),
  ("检出", "CheckoutBranchST1", "checkout-picker/checkout", 185, 169, 982, 537),
] {
  if signedApp { continue }
  let source = refs.appendingPathComponent(ref + ".png")
  let target = shots.appendingPathComponent(shot + ".png")
  guard FileManager.default.fileExists(atPath: source.path) else { continue }
  guard FileManager.default.fileExists(atPath: target.path) else {
    print("Missing \(target.path)")
    measures.append(Measurement(screen: name, anchor: "弹窗截图", passed: false))
    continue
  }
  let original = try Raster(source, y, x, scale: 2)
  let actual = try Raster(target, 0)
  func record(_ title: String, _ a: Int?, _ b: Int?) {
    let delta = a.flatMap { x in b.map { abs(x - $0) } }
    measures.append(
      Measurement(
        screen: name, anchor: title, original: a, actual: b, deviation: delta,
        passed: (delta ?? 99) <= 2))
    if (delta ?? 99) > 2 { print("\(name) \(title): \(a ?? -1) -> \(b ?? -1)") }
  }
  func anchor(_ title: String, _ f: (Raster) -> Int?) { record(title, f(original), f(actual)) }
  // The published checkout capture is cropped just beyond the right content edge.
  if ref != "CheckoutBranchST1" {
    record(
      "面板宽度", ((w - 4)...(w + 5)).first { original.rgb($0, h / 2) < 0xb0b0b0 },
      actual.pixels.pixelsWide)
  }
  record(
    "面板高度", ((h - 4)...(h + 5)).first { original.rgb(w / 2, $0) < 0xb0b0b0 },
    actual.pixels.pixelsHigh)
  anchor("标题栏上缘") { $0.firstY(4...15, 61, 0xd4d4d4) }
  anchor("标题栏下缘") { img in (20...33).last { img.rgb(61, $0) == 0xd4d4d4 } }
  anchor("标题栏左缘") { $0.firstX(2...18, 17, 0xd4d4d4) }
  if ref != "CheckoutBranchST1" {
    anchor("标题栏右缘") { img in ((w - 16)...(w - 4)).last { img.rgb($0, 17) == 0xd4d4d4 } }
  }
  if ref == "create-branch" || ref == "DeleteBranchST1" {
    anchor("内容区左缘") { $0.firstX(1...16, 106, 0xacacac) }
    anchor("内容区右缘") { $0.firstX(583...598, 121, 0xacacac) }
    anchor("内容区上缘") { $0.firstY(64...80, 101, 0xacacac) }
    anchor("内容区下缘") { $0.firstY((h - 21)...(h - 5), 100, 0xacacac) }
    anchor("取消按钮 X") { $0.inkBounds(520...572, (h - 39)...(h - 26))?[0] }
    anchor("取消按钮 Y") { $0.inkBounds(520...572, (h - 39)...(h - 26))?[1] }
    if ref == "create-branch" {
      anchor("指定提交 X") { $0.inkBounds(100...120, 143...160, threshold: 244)?[0] }
      anchor("指定提交 Y") { $0.inkBounds(100...120, 143...160, threshold: 244)?[1] }
      anchor("检出勾选 X") { $0.inkBounds(100...120, 165...181)?[0] }
      anchor("检出勾选 Y") { $0.inkBounds(100...120, 165...181)?[1] }
    } else {
      anchor("分支区上缘") { img in (75...85).first { img.rgb(124, $0) < 0xe0e0e0 } }
      anchor("分支区下缘") { img in (226...233).last { img.rgb(540, $0) < 0xe0e0e0 } }
    }
  } else if ref == "CheckoutBranchST1" {
    anchor("内容区上缘") { $0.firstY(64...77, 61, 0xacacac) }
    anchor("内容区下缘") { $0.firstY(518...529, 178, 0xacacac) }
    anchor("内容区左缘") { $0.firstX(3...14, 181, 0xacacac) }
    anchor("内容区右缘") { $0.firstX(960...973, 115, 0xacacac) }
    anchor("显示远程分支 X") { $0.inkBounds(117...141, 79...96)?[0] }
    anchor("显示远程分支 Y") { $0.inkBounds(117...141, 79...96)?[1] }
    anchor("提交首行左缘") { $0.firstX(5...18, 131, 0x3399ff) }
    anchor("提交首行上缘") { $0.firstY(114...133, 402, 0x3399ff) }
    anchor("提交首行下缘") { img in (130...148).last { img.rgb(402, $0) == 0x3399ff } }
    for (title, x) in [("日期", 670), ("作者", 785), ("提交", 895)] {
      anchor(title + "列左缘") { img in ((x - 6)...(x + 6)).first { img.rgb($0, 105) < 0xf0f0f0 } }
    }
    anchor("文件详情上缘") { $0.firstY(304...319, 300, 0xffffff) }
    anchor("文件详情右缘") { img in (469...476).first { img.rgb($0, 322) < 0xe0e0e0 } }
    anchor("文件首行上缘") { $0.firstY(395...412, 350, 0xbfcddb) }
    anchor("文件首行下缘") { img in (419...437).last { img.rgb(350, $0) == 0xbfcddb } }
    anchor("强制检出 X") { $0.inkBounds(12...30, 498...516, threshold: 235)?[0] }
    anchor("强制检出 Y") { $0.inkBounds(12...30, 498...516, threshold: 235)?[1] }
    anchor("确认按钮 X") { $0.inkBounds(833...888, 501...515)?[0] }
    anchor("确认按钮 Y") { $0.inkBounds(833...888, 501...515)?[1] }
    anchor("取消按钮 X") { $0.inkBounds(908...965, 501...515)?[0] }
    anchor("取消按钮 Y") { $0.inkBounds(908...965, 501...515)?[1] }
  } else if ref == "git-flow" {
    for (title, center) in [("生产", 61), ("开发", 82), ("功能", 140), ("发布", 161), ("修复", 181)] {
      anchor(title + "文本 Y") { $0.inkBounds(125...215, (center - 7)...(center + 7))?[1] }
    }
    anchor("默认值 Y") { $0.inkBounds(16...82, 230...245)?[1] }
    anchor("确认按钮 Y") { $0.inkBounds(246...292, 230...245)?[1] }
    anchor("取消按钮 Y") { $0.inkBounds(318...364, 230...245)?[1] }
  } else {
    anchor("提交区上缘") { $0.firstY(48...62, 180, 0xffffff) }
    anchor("分支图中线") { $0.inkBounds(11...25, 76...87)?[0] }
    anchor("文件区下缘") { img in (399...411).last { img.rgb(236, $0) == 0xffffff } }
    anchor("首个文件上缘") { img in
      (319...343).first { img.rgb(299, $0) != 0xffffff && img.rgb(299, $0) < 0xc5daef }
    }
    anchor("显示远程分支 X") { $0.inkBounds(115...133, 32...49)?[0] }
    anchor("显示远程分支 Y") { $0.inkBounds(115...133, 32...49)?[1] }
  }
}
let encoder = JSONEncoder()
encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
try encoder.encode(measures).write(to: dest)
let passed = measures.filter { $0.passed }.count
print("\(passed)/\(measures.count) within 2 pt")
if passed != measures.count { exit(1) }

// The preview uses the older navigation and is downsampled to 480x316.
// Compare only region colors, independently from the coordinates above.
let gif = refs.appendingPathComponent("dark-original.gif")
if FileManager.default.fileExists(atPath: gif.path) {
  struct ColorCheck: Codable {
    let area: String
    let frame: Int
    let original: String
    let actual: String
    let passed: Bool
  }
  let demo = try Raster(gif, 0)
  let capture = try Raster(
    shots.appendingPathComponent(signedApp ? "dark.png" : "reference-history/dark.png"), 0)
  func dominant(_ image: Raster, _ xs: ClosedRange<Int>, _ ys: ClosedRange<Int>) -> Int {
    var values: [Int: Int] = [:]
    for x in xs {
      for y in ys {
        values[image.rgb(x, y), default: 0] += 1
      }
    }
    return values.max(by: { $0.value < $1.value })!.key
  }
  var colors = [ColorCheck]()
  for (name, frame, refX, refY, liveX, liveY) in [
    ("标签栏", 0, 230...447, 11...17, 446...621, 4...18),
    ("工具栏", 0, 235...367, 24...40, 626...784, 33...69),
    ("侧栏", 0, 2...73, 253...300, 25...160, 410...767),
    ("历史记录", 0, 119...356, 72...167, 669...907, 170...444),
    ("选中行", 0, 267...444, 65...70, 669...907, 131...146),
    ("提交详情", 0, 86...228, 220...242, 544...653, 515...632),
    ("文件列表", 0, 83...228, 269...296, 316...586, 734...808),
    ("差异行号", 0, 241...256, 197...276, 746...797, 531...648),
    ("新增行", 0, 246...468, 197...272, 990...1234, 594...616),
    ("删除行", 75, 265...459, 216...226, 990...1234, 568...591),
  ] {
    demo.pixels.setProperty(.currentFrame, withValue: frame)
    let original = dominant(demo, refX, refY)
    let actual = dominant(capture, liveX, liveY)
    let row = ColorCheck(
      area: name, frame: frame,
      original: String(format: "#%06X", original),
      actual: String(format: "#%06X", actual), passed: original == actual)
    if !row.passed { print("\(name) \(row.original) -> \(row.actual)") }
    colors.append(row)
  }
  let path = dest.deletingLastPathComponent().appendingPathComponent("dark-colors.json")
  try encoder.encode(colors).write(to: path)
  let count = colors.filter { $0.passed }.count
  print("\(count)/\(colors.count) dark theme swatches matched")
  if count != colors.count { exit(1) }
}
