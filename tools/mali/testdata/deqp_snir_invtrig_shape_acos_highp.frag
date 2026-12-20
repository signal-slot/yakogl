precision highp float;
varying highp vec4 v;

void main()
{
	gl_FragColor = vec4(acos(v.xy), acos(v.z), 1.0);
}
