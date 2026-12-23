#version 100
varying mediump vec4 v_color;
attribute mediump vec4 a_0;
attribute mediump vec4 a_1;


void main (void)
{
	mediump vec4 color = vec4(0.0);

	color += vec4(a_0);
	color += vec4(a_1);

	v_color = color;
	gl_Position = color;
}
