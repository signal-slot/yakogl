precision highp float;
uniform float u_scale;
varying vec2 v_coord;

float pick (vec2 p)
{
	if (u_scale > 0.5)
		return p.x * u_scale;
	return p.x - p.y;
}

float mask (vec2 p)
{
	vec2 q = p * u_scale;
	return pick(q);
}

void main (void)
{
	gl_FragColor = vec4(mask(v_coord));
}
