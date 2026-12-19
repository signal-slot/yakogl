attribute vec4 dEQP_Position;
uniform mediump vec4 a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = tan(exp2(a.abgr).wzyx);
}
