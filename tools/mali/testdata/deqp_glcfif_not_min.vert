attribute vec4 dEQP_Position;
attribute vec4 a;
uniform float u;
varying vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = a;
	if (length(a.xy) > abs(a.z))
	{
	}
	else
		v_color.x = u;
}
