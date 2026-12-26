#version 100
varying mediump vec4 v_color;
attribute mediump mat2 a_0;
attribute mediump mat2 a_1;
uniform mediump float u_A;

void main (void)
{
	mediump vec4 color = vec4(0.0);

	if (u_A != 0.0)
	{
		color += vec4(a_0[0], a_0[1]);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_1[0], a_1[1]);
	}

	v_color = color;
	gl_Position = color;
}
