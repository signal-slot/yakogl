/* gm2_vspow_1 (tools/mali/deqp_ref.sh, shim, Mesa 26.2.1; plan #367
 * lower-train-5): a highp vertex pow(x, 2.0) of a clamped falloff, which
 * nir_opt_algebraic.py rewrites to fmul(x, x). An original reduction of the
 * shape, no glmark2 text. */
attribute vec4 pos;
attribute vec3 col;
uniform mat4 mvp;
uniform vec3 lp;
uniform float r;
varying vec3 vd;
void main()
{
	float f = pow(max(1.0 - distance(lp, pos.xyz) / r, 0.0), 2.0);
	vd = col * f;
	gl_Position = mvp * pos;
}
