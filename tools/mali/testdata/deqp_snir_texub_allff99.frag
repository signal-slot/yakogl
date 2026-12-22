precision mediump float;
uniform mediump float h;
varying mediump float g;
varying mediump float f;
vec3 e = vec4(vec4(5.25, -9, -0.5, false).wxyz.w, bvec4(bool(false), float(false), float(0), 0).w, (5 + int(-4)), vec3(0.5, 0, false).sp == sqrt(vec2(0.25, false))).wzx;
vec3 d = vec3(-8.75 - float(float(-6.75)), ivec4(true, -2, 5, true).gbra.x * (ivec4(-3.0, 1.0, true, true)).y, (int(int(3)) + (int(-4))));
varying mediump vec3 c;
varying mediump float b;
uniform samplerCube a;

void main()
{
	gl_FragColor = textureCube(a, vec3(h, g, float(f)) * e * d, exp2(c.t + float(b)));
}
