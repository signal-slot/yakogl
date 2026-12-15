/* The plain vertex shader of deqp_lanewidths_reduced: each varying of the
 * fragment shader from an attribute. */
attribute highp vec4 dEQP_Position;
attribute mediump vec4 a_g;
attribute mediump float a_q;
varying mediump vec4 g;
varying mediump float q;
void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	q = a_q;
}
