varying highp vec4 v_in0;
varying highp vec4 v_in1;
varying highp vec4 v_in2;

void main()
{
	highp float res = faceforward(v_in0.z, v_in1.y, v_in2.x);

	highp vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.y = res;
	color = color * 0.50 + 0.50;
    gl_FragColor = color;
}
