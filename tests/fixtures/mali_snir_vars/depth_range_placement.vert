attribute highp vec4 a_position;
attribute highp float a_index;
uniform highp vec4 u_arr[4];
uniform highp float u_k;
varying mediump vec4 v_color;
void main (void)
{
	v_color = u_arr[int(a_index)] * gl_DepthRange.far + vec4(u_k);
	gl_Position = a_position;
}
