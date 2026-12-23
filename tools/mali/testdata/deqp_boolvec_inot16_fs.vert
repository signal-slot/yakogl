attribute highp vec4 dEQP_Position;
attribute highp vec4 a_in0;
varying mediump vec4 v_in0;

void main()
{
	gl_Position = dEQP_Position;
	v_in0 = a_in0;
}
