precision mediump float;
const float c = float(log2((float(-0.375)) - float(float(-1.875))));
const bool b = bvec2(vec3(4.25, false, -14).s + 0.001 >= log2(float(3.375)), float(1) * exp(float(-0.75))).x;
varying mediump vec4 a;

void main()
{
	gl_FragColor = exp2((vec4(-1, c, -0.875, b)) * a).abrg;
}
