precision highp float;
varying highp vec4 v;

void main()
{
	gl_FragColor = asin(v);
}
