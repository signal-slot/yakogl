attribute highp vec4 a_position;
uniform highp vec4 u_scale;
varying mediump vec4 v_color;
void main (void)
{
	v_color = vec4(gl_DepthRange.diff) * u_scale;
	gl_Position = a_position;
}
