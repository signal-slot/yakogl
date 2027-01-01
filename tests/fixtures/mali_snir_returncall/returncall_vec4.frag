precision highp float;
uniform vec4 u_inner;
uniform vec4 u_outer;
varying vec2 v_coord;

float noise (vec2 p)
{
	return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715))));
}

vec4 dither (vec4 color)
{
	float d = (noise(v_coord) - 0.5) / 255.0;
	return vec4(color.rgb + d, color.a);
}

vec4 gradient (void)
{
	float d = clamp(v_coord.x, 0.0, 1.0);
	return dither(mix(u_inner, u_outer, d));
}

void main (void)
{
	vec4 result = gradient();
	gl_FragColor = result * v_coord.y;
}
