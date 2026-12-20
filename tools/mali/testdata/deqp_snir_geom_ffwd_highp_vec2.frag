varying highp vec4 v_in0;
varying highp vec4 v_in1;
varying highp vec4 v_in2;

void main()
{
	highp vec2 res = faceforward(v_in0.wy, v_in1.yx, v_in2.zy);

	highp vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.yz = res;
	color = color * 0.50 + 0.50;
    gl_FragColor = color;
}
