precision mediump float;
varying mediump vec4 v;

void main()
{
	gl_FragColor = vec4(asin(v.x), asin(v.yzw));
}
