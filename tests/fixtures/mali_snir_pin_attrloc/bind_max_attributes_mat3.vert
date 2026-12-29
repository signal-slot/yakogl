#version 100
varying mediump vec4 v_color;
attribute mediump mat3 a_0;
attribute mediump mat3 a_1;
attribute mediump mat3 a_2;
attribute mediump mat3 a_3;
attribute mediump mat3 a_4;


void main (void)
{
	mediump vec4 color = vec4(0.0);

	color += vec4(a_0);
	color += vec4(a_1);
	color += vec4(a_2);
	color += vec4(a_3);
	color += vec4(a_4);

	v_color = color;
	gl_Position = color;
}
