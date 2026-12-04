import haxe.macro.Context;
import haxe.macro.Expr;

class MenuBuild {
	public static macro function rootFields():Array<Field> {
		var fields = Context.getBuildFields();
		for (name in ["palmetto_set", "palmetto_hide", "palmetto_images"])
			fields.push({name: name, access: [APublic], kind: FVar(macro :Dynamic), pos: Context.currentPos()});
		return fields;
	}
}
