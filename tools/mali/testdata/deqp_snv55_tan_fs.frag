precision mediump float;
varying mediump vec4 v_color;

void main()
{
	gl_FragColor = tan(v_color.wzyx * 3.0);
}
