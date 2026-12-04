import flash.display.Loader;
import flash.display.Shape;
import flash.display.Sprite;
import flash.text.Font;
import flash.text.TextField;
import flash.text.TextFieldAutoSize;
import flash.text.TextFormat;
import flash.text.TextFormatAlign;
import flash.events.Event;
import flash.net.URLRequest;

@:font("BarlowCondensed-Bold.ttf", " -~ -ÿ…›←-↓")
class MenuFontBold extends Font {}

@:font("BarlowCondensed-SemiBold.ttf", " -~ -ÿ…›←-↓")
class MenuFontSemi extends Font {}

@:font("BarlowCondensed-Medium.ttf", " -~ -ÿ…›←-↓")
class MenuFont extends Font {}

class MenuView extends Sprite {
	static inline var X = 64.0;
	static inline var Y = 64.0;
	static inline var W = 420.0;
	static inline var HEAD_H = 54.0;
	static inline var TAB_H = 34.0;
	static inline var ROW_H = 38.0;
	static inline var GAP = 3.0;
	static inline var PAD = 16.0;
	static inline var ICON = 40.0;
	static inline var BORDER = 4.0;
	static inline var MAX_ROWS = 10;
	public static inline var SCALE = 1.35;

	static inline var NAME = "PALMETTO";
	static inline var SLATE = 0x161C26;
	static inline var SLATE_ALPHA = 0.92;
	static inline var TILE = 0x101317;
	static inline var TILE_ALPHA = 0.86;
	static inline var TILE_ON = 0x3A4250;
	static inline var TILE_ON_ALPHA = 0.96;
	static inline var PILL_W = 38.0;
	static inline var PILL_H = 20.0;
	static inline var PILL_OFF = 0x3A4250;
	static inline var WHITE = 0xFFFFFF;
	static inline var PINK = 0xF57FB8;
	static inline var TEAL = 0x62E3C8;
	static inline var DIM = 0x9AA4B2;
	static inline var SOFT = 0xDFE4EA;
	static inline var INK = 0x161C26;

	var bg:Shape;
	var title:TextField;
	var counter:TextField;
	var tab:TextField;
	var labels:Array<TextField> = [];
	var details:Array<TextField> = [];
	var description:TextField;
	var keyCaps:Array<TextField> = [];
	var keyNames:Array<TextField> = [];
	var regular:String;
	var semi:String;
	var bold:String;

	public function new() {
		super();
		Font.registerFont(MenuFont);
		Font.registerFont(MenuFontSemi);
		Font.registerFont(MenuFontBold);
		regular = new MenuFont().fontName;
		semi = new MenuFontSemi().fontName;
		bold = new MenuFontBold().fontName;
		bg = new Shape();
		addChild(bg);
		title = text(bold, 34, WHITE, TextFormatAlign.LEFT);
		counter = text(semi, 18, DIM, TextFormatAlign.LEFT);
		tab = text(semi, 19, PINK, TextFormatAlign.LEFT);
		for (i in 0...MAX_ROWS) {
			labels.push(text(semi, 21, WHITE, TextFormatAlign.LEFT));
			details.push(text(semi, 18, DIM, TextFormatAlign.LEFT));
		}
		description = text(regular, 17, SOFT, TextFormatAlign.LEFT);
		description.wordWrap = true;
		description.multiline = true;
		for (i in 0...3) {
			keyCaps.push(text(bold, 14, INK, TextFormatAlign.CENTER));
			keyNames.push(text(bold, 18, WHITE, TextFormatAlign.LEFT));
		}
		scaleX = scaleY = SCALE;
		x = X * (1 - SCALE);
		y = Y * (1 - SCALE);
		visible = false;
	}

	function text(font:String, size:Int, color:Int, align:TextFormatAlign):TextField {
		var t = new TextField();
		t.embedFonts = true;
		t.selectable = false;
		t.defaultTextFormat = new TextFormat(font, size, color, null, null, null, null, null, align);
		addChild(t);
		return t;
	}

	function place(t:TextField, x:Float, y:Float, w:Float, h:Float, s:String, ?color:Int) {
		t.autoSize = TextFieldAutoSize.NONE;
		t.x = x;
		t.y = y;
		t.width = w;
		t.height = h;
		t.text = s;
		if (color != null) t.textColor = color;
	}

	function rect(x:Float, y:Float, w:Float, h:Float, color:Int, alpha:Float) {
		bg.graphics.beginFill(color, alpha);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	function placeRight(t:TextField, right:Float, y:Float, h:Float, s:String, color:Int) {
		place(t, right - 10, y, 10, h, s, color);
		t.autoSize = TextFieldAutoSize.LEFT;
		t.x = right - t.width;
	}

	function pill(x:Float, y:Float, on:Bool) {
		var r = PILL_H;
		bg.graphics.beginFill(on ? TEAL : PILL_OFF, 1.0);
		bg.graphics.drawRoundRect(x, y, PILL_W, PILL_H, r, r);
		bg.graphics.endFill();
		var k = PILL_H - 6;
		bg.graphics.beginFill(on ? WHITE : DIM, 1.0);
		bg.graphics.drawRoundRect(on ? x + PILL_W - k - 3 : x + 3, y + 3, k, k, k, k);
		bg.graphics.endFill();
	}

	function outline(x:Float, y:Float, w:Float, h:Float) {
		rect(x, y, w, BORDER, WHITE, 1.0);
		rect(x, y + h - BORDER, w, BORDER, WHITE, 1.0);
		rect(x, y, BORDER, h, WHITE, 1.0);
		rect(x + w - BORDER, y, BORDER, h, WHITE, 1.0);
	}

	function hint(i:Int, x:Float, y:Float, key:String, name:String):Float {
		var capW = key.length > 3 && key != "UPDOWN" ? 44.0 : (key == "UPDOWN" ? 30.0 : 34.0);
		bg.graphics.beginFill(WHITE, 1.0);
		bg.graphics.drawRoundRect(x, y + 4, capW, 20, 6, 6);
		bg.graphics.endFill();
		if (key == "UPDOWN") {
			var cx = x + capW / 2, cy = y + 14;
			bg.graphics.beginFill(INK, 1.0);
			bg.graphics.moveTo(cx - 9, cy + 2);
			bg.graphics.lineTo(cx - 3, cy + 2);
			bg.graphics.lineTo(cx - 6, cy - 4);
			bg.graphics.endFill();
			bg.graphics.beginFill(INK, 1.0);
			bg.graphics.moveTo(cx + 3, cy - 2);
			bg.graphics.lineTo(cx + 9, cy - 2);
			bg.graphics.lineTo(cx + 6, cy + 4);
			bg.graphics.endFill();
			key = "";
		}
		place(keyCaps[i], x, y + 4, capW, 22, key);
		place(keyNames[i], x + capW + 6, y, 90, 26, name);
		keyNames[i].autoSize = TextFieldAutoSize.LEFT;
		return x + capW + 6 + keyNames[i].width + 16;
	}

	@:keep public function palmetto_set(titleText:String, search:String, counterText:String, rows:String, highlighted:Int,
			descriptionText:String):Bool {
		bg.graphics.clear();
		var y = Y;

		rect(X, y, W, HEAD_H + TAB_H, SLATE, SLATE_ALPHA);
		place(title, X + PAD, y + 6, W - 2 * PAD - 100, HEAD_H, NAME);
		placeRight(counter, X + W - PAD, y + 18, 26, counterText == null ? "" : counterText, DIM);
		y += HEAD_H;

		var main = titleText == null || titleText == "" || titleText == "Palmetto" || titleText.toUpperCase() == NAME;
		var page = main ? "MAIN MENU" : titleText.toUpperCase();
		var tabText = search == null ? page : (main ? "SEARCH" : page) + ":  " + search.toUpperCase() + "_";
		place(tab, X + PAD, y + 2, W - 2 * PAD, 28, tabText);
		tab.autoSize = TextFieldAutoSize.LEFT;
		rect(X + PAD + 2, y + 28, Math.max(20, tab.width - 4), 2, PINK, 1.0);
		y += TAB_H + GAP;

		var lines = rows == null || rows == "" ? [] : rows.split("\n");
		for (i in 0...MAX_ROWS) {
			var on = i < lines.length;
			labels[i].visible = on;
			details[i].visible = on;
			if (!on) continue;
			var f = lines[i].split("\t");
			var kind = f[0];
			var hi = i == highlighted;
			rect(X, y, W, ROW_H, hi ? TILE_ON : TILE, hi ? TILE_ON_ALPHA : TILE_ALPHA);
			if (hi) outline(X, y, W, ROW_H);
			var right = "";
			var rightColor = DIM;
			switch (kind) {
				case "s":
					right = "›";
					rightColor = hi ? WHITE : DIM;
				case "1":
					right = "ON";
					rightColor = TEAL;
				case "0":
					right = "OFF";
				default:
					right = f.length > 2 ? f[2].toUpperCase() : "";
			}
			var labelText = f.length > 1 ? f[1] : "";
			var indent = 0.0;
			if (labelText.charCodeAt(0) == 1) {
				labelText = labelText.substr(1);
				indent = ICON;
			}
			place(labels[i], X + PAD + indent, y + 4, W - 2 * PAD - 120 - indent, ROW_H, labelText.toUpperCase(), WHITE);
			var rightEdge = X + W - PAD;
			if (kind == "1" || kind == "0") {
				pill(rightEdge - PILL_W, y + (ROW_H - PILL_H) / 2, kind == "1");
				rightEdge -= PILL_W + 10;
			}
			placeRight(details[i], rightEdge, y + 7, ROW_H, right, rightColor);
			y += ROW_H + GAP;
		}
		if (lines.length == 0) {
			rect(X, y, W, ROW_H, TILE, TILE_ALPHA);
			labels[0].visible = true;
			place(labels[0], X + PAD, y + 4, W - 2 * PAD, ROW_H, "NO MATCHES", DIM);
			y += ROW_H + GAP;
		}

		var hasDescription = descriptionText != null && descriptionText != "";
		description.visible = hasDescription;
		if (hasDescription) {
			place(description, X + PAD, y + 6, W - 2 * PAD, 40, descriptionText);
			description.autoSize = TextFieldAutoSize.LEFT;
			rect(X, y, W, description.height + 12, SLATE, SLATE_ALPHA);
			y += description.height + 12;
		}

		y += 8;
		var hx = X;
		hx = hint(0, hx, y, "UPDOWN", "MOVE");
		hx = hint(1, hx, y, "ENTER", "SELECT");
		hint(2, hx, y, "ESC", "BACK");
		visible = true;
		return true;
	}

	@:keep public function palmetto_hide():Bool {
		visible = false;
		return true;
	}
}

class ImageLayer extends Sprite {
	var shown:Map<String, Loader> = new Map();

	public function new() {
		super();
	}

	@:keep public function palmetto_images(spec:String):Bool {
		var keep = new Map<String, Bool>();
		var lines = spec == null || spec == "" ? [] : spec.split("\n");
		for (line in lines) {
			var f = line.split("\t");
			if (f.length < 5) continue;
			var key = f.slice(0, 5).join("\t");
			var visible = f.length < 6 || f[5] != "0";
			keep.set(key, true);
			if (shown.exists(key)) {
				shown.get(key).visible = visible;
				continue;
			}
			var l = new Loader();
			l.x = Std.parseFloat(f[1]);
			l.y = Std.parseFloat(f[2]);
			var w = Std.parseFloat(f[3]), h = Std.parseFloat(f[4]);
			l.contentLoaderInfo.addEventListener(Event.COMPLETE, function(_) {
				l.width = w;
				l.height = h;
			});
			l.visible = visible;
			l.load(new URLRequest(f[0]));
			addChild(l);
			shown.set(key, l);
		}
		for (key in [for (k in shown.keys()) k]) {
			if (!keep.exists(key)) {
				var l = shown.get(key);
				removeChild(l);
				l.unload();
				shown.remove(key);
			}
		}
		return true;
	}
}

class Menu {
	static function main() {
		var m = new MenuView();
		var images = new ImageLayer();
		var root:Dynamic = flash.Lib.current;
		root.addChild(m);
		root.addChild(images);
		root.palmetto_images = images.palmetto_images;
		root.palmetto_set = m.palmetto_set;
		root.palmetto_hide = m.palmetto_hide;
		#if palmetto_preview_images
		images.palmetto_images("https://example.org/x.png\t100\t100\t256\t256");
		#end
		#if palmetto_preview_main
		m.palmetto_set("Palmetto", null, "3/10", "s\tPlayer\t\ns\tCharacter\t\ns\tVehicle\t\ns\tWeapons\t\ns\tTeleport\t\ns\tPolice\t\ns\tWorld\t\ns\tStory & missions\t\ns\tPeople\t\na\tUnload Palmetto\t", 2,
			"Spawn any vehicle, repair, indestructible, power.");
		#elseif palmetto_preview_spawn
		m.palmetto_set("Spawn vehicle", "ban", "2/4",
			"a\tBanshee\tBravado\na\tBanshee 900R\tBravado\na\tBanshee GTS\tBravado\na\tBandito\tBF", 1, "");
		#end
	}
}
