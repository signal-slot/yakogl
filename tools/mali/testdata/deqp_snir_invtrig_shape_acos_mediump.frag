precision mediump float;
varying mediump vec4 v;

void main()
{
	gl_FragColor = vec4(acos(v.xyz), 1.0);
}
