precision mediump float;
uniform mediump vec2 l;

void main()
{
	gl_FragColor = sqrt(l).xyxy;
}
