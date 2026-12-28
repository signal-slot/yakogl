attribute highp vec2 a_0;
attribute highp vec2 a_1;
attribute highp vec2 a_2;
attribute highp vec2 a_3;
attribute highp vec2 a_4;
attribute highp vec2 a_5;
attribute highp vec2 a_6;
attribute highp vec2 a_7;
uniform highp float u_coordScale;
uniform highp float u_colorScale;
varying mediump vec4 v_color;
void main(void)
{
	gl_PointSize = 1.0;
	highp vec2 coord = vec2(1.0, 1.0);
	highp vec3 color = vec3(1.0, 1.0, 1.0);
	coord = a_0.xy;
	color.rg = color.rg * a_1.xy;
	color.rg = color.rg * a_2.xy;
	color.rg = color.rg * a_3.xy;
	color.rg = color.rg * a_4.xy;
	color.rg = color.rg * a_5.xy;
	color.rg = color.rg * a_6.xy;
	color.rg = color.rg * a_7.xy;
	v_color = vec4(u_colorScale * color, 1.0);
	gl_Position = vec4(u_coordScale * coord, 1.0, 1.0);
}
