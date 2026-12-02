/* gm2_vspow_4 (tools/mali/deqp_ref.sh, shim, Mesa 26.2.1; plan #367
 * lower-train-5): pow(y, 2.0) of a mediump local copied from an attribute
 * lane, stored to a mediump varying. An original reduction, no glmark2
 * text. */
attribute vec4 pos;
uniform mat4 mvp;
varying mediump float vd;
void main()
{
	mediump float y = pos.y;
	vd = pow(y, 2.0);
	gl_Position = mvp * pos;
}
