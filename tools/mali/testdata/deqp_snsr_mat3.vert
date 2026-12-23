#version 100
varying mediump vec4 v_color;
attribute mediump mat3 a_0;
attribute mediump mat3 a_16;
attribute mediump mat3 a_1;
attribute mediump mat3 a_17;
attribute mediump mat3 a_2;
attribute mediump mat3 a_18;
attribute mediump mat3 a_3;
attribute mediump mat3 a_19;
attribute mediump mat3 a_4;
attribute mediump mat3 a_20;

uniform mediump float u_A;

void main (void)
{
	mediump vec4 color = vec4(0.0);

	if (u_A != 0.0)
	{
		color += vec4(a_0);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_16);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_1);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_17);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_2);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_18);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_3);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_19);
	}
	if (u_A != 0.0)
	{
		color += vec4(a_4);
	}
	if (u_A == 0.0)
	{
		color += vec4(a_20);
	}

	v_color = color;
	gl_Position = color;
}
