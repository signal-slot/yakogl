precision highp float;
uniform vec4 u_ext;
uniform float u_radius;
varying vec2 v_coord;

float mask (vec2 p)
{
	if (u_radius > 0.0) {
		float distance = length(p) - u_radius;
		return clamp(0.5 - distance * min(u_ext.z, u_ext.w), 0.0, 1.0);
	}
	vec2 sc = abs(p) - u_ext.xy;
	sc = vec2(0.5, 0.5) - sc * u_ext.zw;
	return clamp(sc.x, 0.0, 1.0) * clamp(sc.y, 0.0, 1.0);
}

void main (void)
{
	gl_FragColor = vec4(mask(v_coord));
}
