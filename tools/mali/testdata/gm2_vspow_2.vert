/* gm2_vspow_2 (tools/mali/deqp_ref.sh, shim, Mesa 26.2.1; plan #367
 * lower-train-5): pow(x, 2.0) of an attribute lane, its product read by a
 * sum. An original reduction, no glmark2 text. */
attribute vec4 pos;
uniform mat4 mvp;
uniform float k;
varying float vd;
void main()
{
	vd = pow(pos.y, 2.0) + k;
	gl_Position = mvp * pos;
}
