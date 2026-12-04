import haxe.macro.Context;
import haxe.macro.Expr;

class WidgetsBuild {
	public static macro function rootFields():Array<Field> {
		var fields = Context.getBuildFields();
		for (name in ["buttons", "timer", "remaining", "countdown", "clear"])
			fields.push({name: name, access: [APublic], kind: FVar(macro :Dynamic), pos: Context.currentPos()});
		return fields;
	}
}
