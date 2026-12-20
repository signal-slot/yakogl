varying mediump vec4 v_in0;
varying mediump vec4 v_in1;
varying mediump vec4 v_in2;

void main()
{
	mediump vec4 res = faceforward(v_in0.zwxy, v_in1.wzyx, v_in2.xwyz);

	mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);
	color.xyzw = res;
	color = color * 0.50 + 0.50;
    gl_FragColor = color;
}
