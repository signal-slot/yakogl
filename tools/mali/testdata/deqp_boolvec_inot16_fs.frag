precision mediump float;
varying mediump vec4 v_in0;

void main()
{
	bool a = (v_in0.x > 0.5) && (v_in0.y > 0.25);
	bool c = v_in0.z > 0.75;
	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = a ? 1.0 : 0.5;
	color.y = (!a && c) ? 0.25 : 1.0;
	gl_FragColor = color;
}
