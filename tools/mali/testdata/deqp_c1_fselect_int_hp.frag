varying mediump vec4 v_in0;
varying highp vec4 v_in1;
varying highp vec4 v_in2;

void main()
{
	bool in0 = (v_in0.z > 0.0);
	highp int in1 = int(v_in1.x);
	highp int in2 = int(v_in2.y);
	highp int res = int(0.0);

	res = in0 ? in1 : in2;

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.x = float(res);
	color = color * 0.10 + 0.50;
    gl_FragColor = color;
}
