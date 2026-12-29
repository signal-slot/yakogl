#version 100
varying mediump vec4 v_color;
attribute mediump vec2 a_0;
attribute mediump vec2 a_1;
attribute mediump vec2 a_2;
attribute mediump vec2 a_3;
attribute mediump vec2 a_4;
attribute mediump vec2 a_5;
attribute mediump vec2 a_6;
attribute mediump vec2 a_7;
attribute mediump vec2 a_8;
attribute mediump vec2 a_9;
attribute mediump vec2 a_10;
attribute mediump vec2 a_11;
attribute mediump vec2 a_12;
attribute mediump vec2 a_13;
attribute mediump vec2 a_14;
attribute mediump vec2 a_15;


void main (void)
{
	mediump vec4 color = vec4(0.0);

	color += vec4(a_0.xy, a_0.yx);
	color += vec4(a_1.xy, a_1.yx);
	color += vec4(a_2.xy, a_2.yx);
	color += vec4(a_3.xy, a_3.yx);
	color += vec4(a_4.xy, a_4.yx);
	color += vec4(a_5.xy, a_5.yx);
	color += vec4(a_6.xy, a_6.yx);
	color += vec4(a_7.xy, a_7.yx);
	color += vec4(a_8.xy, a_8.yx);
	color += vec4(a_9.xy, a_9.yx);
	color += vec4(a_10.xy, a_10.yx);
	color += vec4(a_11.xy, a_11.yx);
	color += vec4(a_12.xy, a_12.yx);
	color += vec4(a_13.xy, a_13.yx);
	color += vec4(a_14.xy, a_14.yx);
	color += vec4(a_15.xy, a_15.yx);

	v_color = color;
	gl_Position = color;
}
