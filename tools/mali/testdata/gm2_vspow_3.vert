/* gm2_vspow_3 (tools/mali/deqp_ref.sh, shim, Mesa 26.2.1; plan #367
 * lower-train-5): pow(x, 2.0) of a computed lane, its product scaled by a
 * uniform's lane and stored. An original reduction, no glmark2 text. */
attribute vec4 pos;
uniform mat4 mvp;
uniform vec4 c;
varying vec3 vd;
void main()
{
	float f = pow(1.0 - pos.x, 2.0);
	vd = c.rgb * vec3(f * c.a);
	gl_Position = mvp * pos;
}
